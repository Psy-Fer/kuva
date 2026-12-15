use std::io::{self, Read};
use std::path::Path;
use std::str::FromStr;

use clap::Args;

/// A column selector.
///
/// From the CLI, a value may be prefixed to force an interpretation:
/// - `idx:N` / `index:N` / `#N` -> a 0-based index, never reinterpreted (`ForcedIndex`)
/// - `name:X` / `col:X` -> always a column name (`Name`), even if `X` is all-digits
/// - a bare all-digit token -> `Index` (index-first, with the out-of-range name fallback in
///   [`DataTable::resolve`]); a bare non-numeric token -> `Name`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ColSpec {
    /// Bare numeric token: a 0-based index that falls back to a header column *named* by that
    /// number when the index is out of range (issue #109).
    Index(usize),
    /// A column name (from `name:`/`col:`, or any non-numeric bare token).
    Name(String),
    /// An explicit 0-based index (from `idx:`/`index:`/`#`): never resolved to a name.
    ForcedIndex(usize),
    /// A 0-based index range (`2..5`, `2..=5`, `3..`, `..4`, `..`). Multi-column: expands
    /// via [`DataTable::expand_columns`]; invalid for single-column arguments.
    Range {
        start: Option<usize>,
        end: Option<usize>,
        inclusive: bool,
    },
    /// A glob over header names (`sum_*`, `*_A`, `y*`, `*mid*`). Multi-column: expands via
    /// [`DataTable::expand_columns`]; invalid for single-column arguments.
    Glob(String),
}

impl FromStr for ColSpec {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Explicit index override: `idx:N`, `index:N`, or `#N`.
        for pfx in ["idx:", "index:", "#"] {
            if let Some(rest) = s.strip_prefix(pfx) {
                let i = rest.parse::<usize>().map_err(|_| {
                    format!("'{s}': '{rest}' after '{pfx}' is not a 0-based column index")
                })?;
                return Ok(ColSpec::ForcedIndex(i));
            }
        }
        // Explicit name override: `name:X` or `col:X` (X may be all-digits or contain `..`/`*`).
        for pfx in ["name:", "col:"] {
            if let Some(rest) = s.strip_prefix(pfx) {
                return Ok(ColSpec::Name(rest.to_string()));
            }
        }
        // Index range: `a..b`, `a..=b`, `a..`, `..b`, `..`.
        if s.contains("..") {
            let (sep, inclusive) = if s.contains("..=") {
                ("..=", true)
            } else {
                ("..", false)
            };
            let (lhs, rhs) = s.split_once(sep).unwrap();
            let parse_end = |t: &str| -> Result<Option<usize>, String> {
                if t.is_empty() {
                    Ok(None)
                } else {
                    t.parse::<usize>()
                        .map(Some)
                        .map_err(|_| format!("'{s}': '{t}' is not a 0-based index in a range"))
                }
            };
            return Ok(ColSpec::Range {
                start: parse_end(lhs)?,
                end: parse_end(rhs)?,
                inclusive,
            });
        }
        // Glob over header names.
        if s.contains('*') {
            return Ok(ColSpec::Glob(s.to_string()));
        }
        // Bare token: numeric -> index (heuristic), else name.
        if let Ok(i) = s.parse::<usize>() {
            Ok(ColSpec::Index(i))
        } else {
            Ok(ColSpec::Name(s.to_string()))
        }
    }
}

impl ColSpec {
    /// True for selectors that expand to (potentially) several columns: ranges and globs.
    /// Used by subcommands to route a single such selector into their multi-column path.
    pub fn is_multi(&self) -> bool {
        matches!(self, ColSpec::Range { .. } | ColSpec::Glob(_))
    }
}

/// Most cells a dense matrix built from the input may have: the wide
/// heatmap/clustermap limit, also applied to long-format pivots.
pub(crate) const CELL_LIMIT: usize = 1_000_000;

/// Check a pivot of `rows` distinct row keys by `cols` distinct column keys
/// against [`CELL_LIMIT`] before the dense matrix is allocated. Each input
/// line can add a new row and a new column, so the matrix grows with the
/// square of the input size.
pub(crate) fn check_pivot_cells(
    what: &str,
    rows: usize,
    row_name: &str,
    cols: usize,
    col_name: &str,
) -> Result<(), String> {
    match rows.checked_mul(cols) {
        Some(n) if n <= CELL_LIMIT => Ok(()),
        _ => Err(format!(
            "{what} would need a {rows} x {cols} matrix ({rows} distinct {row_name} x {cols} \
             distinct {col_name}), over the {CELL_LIMIT} cell limit. Aggregate the data, or \
             check that the right columns are selected."
        )),
    }
}

/// Most header entries that the globs of one column-selector list may be matched against
/// in [`DataTable::expand_columns`]. Each distinct glob scans the header, so a long list of
/// globs over a very wide header would otherwise take selectors x columns steps.
pub(crate) const MAX_GLOB_SCAN_CELLS: usize = 1 << 25;

/// First column at or after `i` that no selector has taken yet, or `next.len() - 1` (the
/// column count) when there is none. Halves the paths it walks, so a series of calls costs
/// about one step per column overall.
fn first_unselected(next: &mut [usize], mut i: usize) -> usize {
    while next[i] != i {
        let j = next[i];
        next[i] = next[j];
        i = j;
    }
    i
}

/// Simple glob match: `*` matches any run of characters. Supports prefix (`a*`), suffix (`*a`),
/// contains (`*a*`), and interior (`a*b*c`) patterns. No character classes or escaping.
pub(crate) fn glob_match(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    if !name.starts_with(parts[0]) {
        return false;
    }
    let mut pos = parts[0].len();
    let last = parts.len() - 1;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            continue;
        }
        if i == last {
            // Final literal must be a suffix of the remaining tail.
            return name[pos..].ends_with(part);
        }
        if part.is_empty() {
            continue;
        }
        match name[pos..].find(part) {
            Some(idx) => pos += idx + part.len(),
            None => return false,
        }
    }
    true
}

#[derive(Args, Debug)]
#[command(next_help_heading = "Input")]
pub struct InputArgs {
    /// Input file (TSV, CSV, or Parquet). Omit or pass "-" to read from stdin.
    pub input: Option<std::path::PathBuf>,

    /// Treat the first row as data even if it looks like a header.
    #[arg(long)]
    pub no_header: bool,

    /// Treat the first row as a header even if it looks like data (e.g. all-numeric
    /// column names). Overrides the auto-detection.
    #[arg(long, conflicts_with = "no_header")]
    pub header: bool,

    /// Override the field delimiter (default: auto-detect from extension or content).
    #[arg(long, short = 'd')]
    pub delimiter: Option<char>,
}

impl InputArgs {
    /// Resolve the `--header` / `--no-header` flags to a `HeaderMode`.
    /// clap guarantees the two flags are mutually exclusive.
    pub fn header_mode(&self) -> HeaderMode {
        if self.header {
            HeaderMode::Header
        } else if self.no_header {
            HeaderMode::NoHeader
        } else {
            HeaderMode::Auto
        }
    }
}

/// How the first row of a CSV/TSV input should be treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeaderMode {
    /// Auto-detect whether the first row is a header (the default).
    #[default]
    Auto,
    /// Force the first row to be treated as a header.
    Header,
    /// Force the first row to be treated as data.
    NoHeader,
}

/// The column names of a [`DataTable`]. It derefs to the list of names.
///
/// [`DataTable::group_by`] gives every group the same `Arc<Header>`, so grouping a table
/// with a wide header doesn't copy the header once per group. The name index is built the
/// first time a column is looked up by name and is then shared by every group, so resolving
/// a name costs one hash lookup per group instead of a scan of the header.
#[derive(Debug)]
pub struct Header {
    names: Vec<String>,
    by_name: std::sync::OnceLock<std::collections::HashMap<String, usize>>,
}

impl Header {
    pub fn new(names: Vec<String>) -> Self {
        Header {
            names,
            by_name: std::sync::OnceLock::new(),
        }
    }

    /// Index of the first column called `name`.
    pub fn position(&self, name: &str) -> Option<usize> {
        self.by_name
            .get_or_init(|| {
                let mut map = std::collections::HashMap::with_capacity(self.names.len());
                for (i, n) in self.names.iter().enumerate() {
                    map.entry(n.clone()).or_insert(i);
                }
                map
            })
            .get(name)
            .copied()
    }
}

impl std::ops::Deref for Header {
    type Target = [String];
    fn deref(&self) -> &[String] {
        &self.names
    }
}

/// Parsed tabular data.
#[derive(Debug, Clone)]
pub struct DataTable {
    pub header: Option<std::sync::Arc<Header>>,
    /// Data rows (header excluded).
    pub rows: Vec<Vec<String>>,
}

impl DataTable {
    /// Check that every data row, and the header if there is one, has as many
    /// fields as the first data row. The CSV reader accepts ragged rows, and a
    /// matrix read from them would be misaligned.
    pub fn check_rectangular(&self) -> Result<(), String> {
        let Some(width) = self.rows.first().map(Vec::len) else {
            return Ok(());
        };
        if let Some(h) = &self.header {
            if h.len() != width {
                return Err(format!(
                    "the header has {} fields but the first data row has {width}; \
                     every row needs the same number of fields",
                    h.len()
                ));
            }
        }
        if let Some((i, row)) = self.rows.iter().enumerate().find(|(_, r)| r.len() != width) {
            return Err(format!(
                "data row {} has {} fields but the first data row has {width}; \
                 every row needs the same number of fields",
                i + 1,
                row.len()
            ));
        }
        Ok(())
    }

    /// Read and parse input from a file path or stdin.
    ///
    /// `project` lists the columns to read.  For parquet files only the
    /// requested columns are decoded from disk (projected Arrow read), keeping
    /// memory and time proportional to the selected columns rather than the
    /// full schema.  Pass an empty slice to read every column.  For CSV/TSV
    /// the parameter is accepted but ignored — the whole file is always read.
    ///
    /// When the `parquet` feature is enabled, `.parquet` files and parquet
    /// piped via stdin (detected by magic bytes `PAR1`) are handled
    /// automatically; no flag is needed.
    #[cfg_attr(not(feature = "parquet"), allow(unused_variables))]
    pub fn parse(
        input: Option<&Path>,
        header: HeaderMode,
        delim_override: Option<char>,
        project: &[ColSpec],
    ) -> Result<Self, String> {
        match input {
            Some(p) if p.to_str() != Some("-") => {
                #[cfg(feature = "parquet")]
                if p.extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.eq_ignore_ascii_case("parquet"))
                    .unwrap_or(false)
                {
                    if header != HeaderMode::Auto {
                        eprintln_safe!(
                            "warning: --header/--no-header is ignored for parquet input"
                        );
                    }
                    if delim_override.is_some() {
                        eprintln_safe!("warning: --delimiter is ignored for parquet input");
                    }
                    let file = std::fs::File::open(p)
                        .map_err(|e| format!("Cannot open {}: {e}", p.display()))?;
                    return from_parquet_projected(file, project);
                }
                let content = std::fs::read_to_string(p)
                    .map_err(|e| format!("Cannot read {}: {e}", p.display()))?;
                Self::parse_str(&content, input, header, delim_override)
            }
            _ => {
                let mut buf = Vec::new();
                io::stdin()
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("Cannot read stdin: {e}"))?;

                #[cfg(feature = "parquet")]
                if sniff_parquet(&buf) {
                    if header != HeaderMode::Auto {
                        eprintln_safe!(
                            "warning: --header/--no-header is ignored for parquet input"
                        );
                    }
                    if delim_override.is_some() {
                        eprintln_safe!("warning: --delimiter is ignored for parquet input");
                    }
                    return from_parquet_projected(bytes::Bytes::from(buf), project);
                }

                let content =
                    String::from_utf8(buf).map_err(|e| format!("stdin is not valid UTF-8: {e}"))?;
                Self::parse_str(&content, None, header, delim_override)
            }
        }
    }

    pub(crate) fn parse_str(
        content: &str,
        input: Option<&Path>,
        header: HeaderMode,
        delim_override: Option<char>,
    ) -> Result<Self, String> {
        let delim = if let Some(d) = delim_override {
            d
        } else if let Some(p) = input {
            match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
                "csv" => ',',
                "tsv" | "txt" => '\t',
                _ => sniff_delim(content),
            }
        } else {
            sniff_delim(content)
        };

        let mut rdr = csv::ReaderBuilder::new()
            .delimiter(delim as u8)
            .has_headers(false)
            .flexible(true)
            .trim(csv::Trim::All)
            .from_reader(content.as_bytes());

        let mut all_records: Vec<Vec<String>> = rdr
            .records()
            .filter_map(|r| r.ok())
            .filter(|r| !r.iter().all(|f| f.trim().is_empty()))
            .map(|r| r.iter().map(|f| f.to_string()).collect())
            .collect();

        if all_records.is_empty() {
            return Err("Input is empty".to_string());
        }

        let has_header = match header {
            HeaderMode::NoHeader => false,
            HeaderMode::Header => true,
            HeaderMode::Auto => detect_header(&all_records),
        };

        let (header, rows) = if has_header {
            let h = all_records.remove(0);
            (Some(std::sync::Arc::new(Header::new(h))), all_records)
        } else {
            (None, all_records)
        };

        Ok(DataTable { header, rows })
    }

    /// Resolve a `ColSpec` to a 0-based column index.
    pub fn resolve(&self, col: &ColSpec) -> Result<usize, String> {
        match col {
            ColSpec::Index(i) => {
                // A numeric token is normally a 0-based index. But because `--x 2024` parses to
                // `Index(2024)`, an all-numeric column *name* (e.g. a year) could never be selected.
                // So when the index is out of range and the file has a header, fall back to a column
                // literally named by that number. In-range indices are untouched, keeping existing
                // "numeric = index" behaviour fully backward compatible (issue #109).
                if let Some(header) = self.header.as_ref() {
                    if *i >= header.len() {
                        let as_name = i.to_string();
                        if let Some(pos) = header.position(&as_name) {
                            return Ok(pos);
                        }
                    }
                }
                Ok(*i)
            }
            // Explicit `idx:`/`#`: a pure index, never reinterpreted as a name.
            ColSpec::ForcedIndex(i) => Ok(*i),
            ColSpec::Name(name) => {
                let header = self.header.as_ref().ok_or_else(|| {
                    format!(
                        "Column name '{name}' requested but no header row was detected. \
                             Use --header to force treating the first row as a header, or \
                             use a 0-based integer index instead."
                    )
                })?;
                header.position(name).ok_or_else(|| {
                    format!(
                        "Column '{name}' not found. Available columns: {}",
                        header.join(", ")
                    )
                })
            }
            ColSpec::Range { .. } | ColSpec::Glob(_) => Err(
                "a column range or glob selects multiple columns and cannot be used for a \
                 single-column argument (only for multi-column ones like --y)"
                    .to_string(),
            ),
        }
    }

    /// Number of columns: the header width, or the widest data row.
    fn n_cols(&self) -> usize {
        self.header
            .as_ref()
            .map(|h| h.len())
            .unwrap_or_else(|| self.rows.iter().map(|r| r.len()).max().unwrap_or(0))
    }

    /// Expand a list of selectors (which may include ranges and globs) into concrete per-column
    /// specs, in order, de-duplicated. Single selectors pass through unchanged.
    ///
    /// The work is linear in the number of selectors plus the number of columns, except for
    /// globs: each distinct glob is matched against the header until every column has been
    /// selected, and after that only until its first match. The header entries visited by all
    /// globs together are limited to [`MAX_GLOB_SCAN_CELLS`]; past that this returns an error.
    pub fn expand_columns(&self, cols: &[ColSpec]) -> Result<Vec<ColSpec>, String> {
        self.expand_columns_within(cols, MAX_GLOB_SCAN_CELLS)
    }

    /// [`expand_columns`](Self::expand_columns) with `max_glob_cells` in place of
    /// [`MAX_GLOB_SCAN_CELLS`].
    fn expand_columns_within(
        &self,
        cols: &[ColSpec],
        max_glob_cells: usize,
    ) -> Result<Vec<ColSpec>, String> {
        let ncols = self.n_cols();
        let mut out: Vec<ColSpec> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        // Columns below `ncols` that are selected, counted once each.
        let mut selected_in_range = 0usize;
        // `next[i]` leads to the first unselected column at or after `i` (path halving), so
        // ranges skip columns already taken. Built when the first range needs it.
        let mut next: Vec<usize> = Vec::new();
        let mut glob_cells = 0usize;
        let mut push = |idx: usize,
                        out: &mut Vec<ColSpec>,
                        next: &mut Vec<usize>,
                        selected_in_range: &mut usize| {
            if seen.insert(idx) {
                out.push(ColSpec::ForcedIndex(idx));
                if idx < ncols {
                    *selected_in_range += 1;
                    if !next.is_empty() {
                        next[idx] = idx + 1;
                    }
                }
            }
        };
        let mut distinct = std::collections::HashSet::new();
        for col in cols {
            // A repeated selector selects nothing new, and an error would have come from its
            // first use.
            if !distinct.insert(col) {
                continue;
            }
            match col {
                ColSpec::Range {
                    start,
                    end,
                    inclusive,
                } => {
                    let lo = start.unwrap_or(0);
                    let hi = match end {
                        Some(e) if *inclusive => e.saturating_add(1),
                        Some(e) => *e,
                        None => ncols,
                    }
                    .min(ncols);
                    // Like a glob with no match, a range that selects nothing
                    // is an error, so no caller is left with an empty list.
                    if lo >= hi {
                        let fmt = |v: &Option<usize>| v.map_or(String::new(), |v| v.to_string());
                        let op = if *inclusive { "..=" } else { ".." };
                        return Err(format!(
                            "column range '{}{op}{}' selects no columns (the input has {ncols}, \
                             numbered from 0)",
                            fmt(start),
                            fmt(end)
                        ));
                    }
                    if next.is_empty() {
                        next = (0..=ncols).collect();
                        for c in out.iter() {
                            if let ColSpec::ForcedIndex(i) = c {
                                if *i < ncols {
                                    next[*i] = i + 1;
                                }
                            }
                        }
                    }
                    let mut i = first_unselected(&mut next, lo);
                    while i < hi {
                        push(i, &mut out, &mut next, &mut selected_in_range);
                        i = first_unselected(&mut next, i + 1);
                    }
                }
                ColSpec::Glob(pattern) => {
                    let header = self.header.as_ref().ok_or_else(|| {
                        format!("glob '{pattern}' needs a header row (use --header)")
                    })?;
                    let mut any = false;
                    for (i, name) in header.iter().enumerate() {
                        // Once every column is selected, a glob can add nothing; it only has
                        // to match something.
                        if any && selected_in_range >= ncols {
                            break;
                        }
                        glob_cells += 1;
                        if glob_cells > max_glob_cells {
                            return Err(format!(
                                "the column globs would need more than {max_glob_cells} \
                                 header comparisons ({} columns); use fewer globs, or a column \
                                 range",
                                header.len()
                            ));
                        }
                        if glob_match(pattern, name) {
                            push(i, &mut out, &mut next, &mut selected_in_range);
                            any = true;
                        }
                    }
                    if !any {
                        return Err(format!(
                            "glob '{pattern}' matched no columns. Available: {}",
                            header.join(", ")
                        ));
                    }
                }
                // Single selectors resolve now so the result is a flat, concrete list.
                other => {
                    let idx = self.resolve(other)?;
                    push(idx, &mut out, &mut next, &mut selected_in_range)
                }
            }
        }
        Ok(out)
    }

    /// Extract a column as f64 values.
    pub fn col_f64(&self, col: &ColSpec) -> Result<Vec<f64>, String> {
        let idx = self.resolve(col)?;
        self.rows
            .iter()
            .enumerate()
            .map(|(row_i, row)| {
                let s = row
                    .get(idx)
                    .ok_or_else(|| format!("Row {row_i}: no column at index {idx}"))?;
                let v = s
                    .parse::<f64>()
                    .map_err(|_| format!("Row {row_i}: cannot parse '{s}' as a number"))?;
                // Reject non-finite values (inf / NaN) here rather than letting them silently
                // corrupt axis auto-ranging. Subcommands that read via `col_f64_opt` (scatter,
                // line, histogram) instead treat them as missing / clampable (issue #108).
                if v.is_finite() {
                    Ok(v)
                } else {
                    Err(format!("Row {row_i}: value '{s}' is not finite (inf/NaN)"))
                }
            })
            .collect()
    }

    pub fn col_pvalues(&self, col: &ColSpec, negative_log10: bool) -> Result<Vec<f64>, String> {
        self.col_f64(col)?
            .into_iter()
            .enumerate()
            .map(|(row_i, v)| {
                if negative_log10 {
                    if v < 0.0 {
                        return Err(format!("Row {row_i}: -log10(p) value {v} is negative"));
                    }
                    Ok(10.0_f64.powf(-v))
                } else if (0.0..=1.0).contains(&v) {
                    Ok(v)
                } else {
                    Err(format!("Row {row_i}: p-value {v} is outside [0, 1]"))
                }
            })
            .collect()
    }

    /// Extract a numeric column, treating empty / NA-token cells as missing (`None`) rather than
    /// erroring. A non-empty cell that is neither an NA token nor a number is still a hard error
    /// (keeps the wrong-column-selection safety net). See issue #108.
    ///
    /// `clamp = (min, max)` clips finite values into the given bounds and, crucially, maps `+inf`
    /// to `max` and `-inf` to `min` (so an infinite value can be capped at a real number rather
    /// than dropped). Any value still non-finite after clamping (e.g. `-inf` with no lower bound,
    /// or `NaN`) is treated as missing, because it is not plottable and would corrupt axis
    /// auto-ranging. Pass `(None, None)` for no clamping (the default: all non-finite → missing).
    pub fn col_f64_opt(
        &self,
        col: &ColSpec,
        na: &NaSet,
        clamp: (Option<f64>, Option<f64>),
    ) -> Result<Vec<Option<f64>>, String> {
        let idx = self.resolve(col)?;
        self.rows
            .iter()
            .enumerate()
            .map(|(row_i, row)| {
                let s = row
                    .get(idx)
                    .ok_or_else(|| format!("Row {row_i}: no column at index {idx}"))?;
                parse_cell_opt(s, na, clamp).map_err(|e| format!("Row {row_i}: {e}"))
            })
            .collect()
    }

    /// Extract a column as f64 Unix timestamps (seconds), parsing each cell with
    /// `format` (a chrono strftime pattern, e.g. `"%Y-%m-%d"` or `"%m/%d/%Y %H:%M"`).
    ///
    /// Tries a full datetime parse first, falling back to a date-only parse at
    /// midnight UTC when `format` has no time component — the same UTC-midnight
    /// convention as `kuva::render::datetime::ymd`.
    pub fn col_date_f64(&self, col: &ColSpec, format: &str) -> Result<Vec<f64>, String> {
        let idx = self.resolve(col)?;
        self.rows
            .iter()
            .enumerate()
            .map(|(row_i, row)| {
                let s = row
                    .get(idx)
                    .ok_or_else(|| format!("Row {row_i}: no column at index {idx}"))?;
                parse_date_to_timestamp(s, format).ok_or_else(|| {
                    format!("Row {row_i}: cannot parse '{s}' as a date/time with format '{format}'")
                })
            })
            .collect()
    }

    /// Extract a column as strings.
    pub fn col_str(&self, col: &ColSpec) -> Result<Vec<String>, String> {
        let idx = self.resolve(col)?;
        self.rows
            .iter()
            .enumerate()
            .map(|(row_i, row)| {
                row.get(idx)
                    .cloned()
                    .ok_or_else(|| format!("Row {row_i}: no column at index {idx}"))
            })
            .collect()
    }

    /// Return a human-readable name for a column: the header name when available,
    /// or `"col_N"` for index-based specs with no header.
    pub fn col_display_name(&self, col: &ColSpec) -> String {
        match col {
            ColSpec::Name(n) => n.clone(),
            ColSpec::Index(i) | ColSpec::ForcedIndex(i) => {
                // Route through resolve() so a numeric name that fell back to a header column
                // (e.g. "2024") shows its label rather than "col_2024".
                let idx = self.resolve(col).unwrap_or(*i);
                self.header
                    .as_ref()
                    .and_then(|h| h.get(idx))
                    .cloned()
                    .unwrap_or_else(|| format!("col_{i}"))
            }
            // Multi-column selectors are expanded (via expand_columns) before display; a bare
            // call here is a fallback only.
            ColSpec::Range { .. } => "range".to_string(),
            ColSpec::Glob(p) => p.clone(),
        }
    }

    /// Split the table into groups by the distinct values in `col`.
    ///
    /// Groups are returned in first-seen order.
    pub fn group_by(&self, col: &ColSpec) -> Result<Vec<(String, DataTable)>, String> {
        use std::collections::HashMap;
        let idx = self.resolve(col)?;
        let mut order: Vec<String> = Vec::new();
        let mut map: HashMap<String, Vec<Vec<String>>> = HashMap::new();

        for row in &self.rows {
            let key = row.get(idx).cloned().unwrap_or_default();
            if !map.contains_key(&key) {
                order.push(key.clone());
            }
            map.entry(key).or_default().push(row.clone());
        }

        Ok(order
            .into_iter()
            .map(|name| {
                let rows = map.remove(&name).unwrap();
                (
                    name,
                    DataTable {
                        // Shared, so a wide header isn't copied into every group.
                        header: self.header.clone(),
                        rows,
                    },
                )
            })
            .collect())
    }
}

/// Parse `s` as a date/time in `format`, returning a Unix timestamp (seconds).
/// Tries a full datetime parse first; falls back to a date-only parse anchored
/// at midnight UTC (so a pure-date format like `"%Y-%m-%d"` works without the
/// caller needing to add a fake time-of-day to the format string).
fn parse_date_to_timestamp(s: &str, format: &str) -> Option<f64> {
    use chrono::{NaiveDate, NaiveDateTime};
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, format) {
        return Some(dt.and_utc().timestamp() as f64);
    }
    let date = NaiveDate::parse_from_str(s, format).ok()?;
    Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp() as f64)
}

/// Auto-detect whether the first row of a parsed table is a header.
///
/// Two independent signals, either of which marks row 0 as a header:
///  1. The first cell of row 0 is non-numeric (the long-standing heuristic).
///  2. Some column is non-numeric in row 0 but numeric in every non-empty cell
///     below it, i.e. a text label sitting atop an otherwise numeric column.
///
/// Signal 2 catches cases the first-cell check alone misses, e.g. a leading
/// numeric key column masking a header (`5,data` / `0,1` / `1,2` — issue #111).
/// The rule is a strict superset of the old first-cell check, so it never
/// *removes* a detection the old behaviour made; it only adds new ones.
/// Genuinely ambiguous inputs (all-numeric headers, header-less all-text data)
/// are what the explicit `--header` / `--no-header` flags are for.
fn detect_header(records: &[Vec<String>]) -> bool {
    let first = match records.first() {
        Some(r) => r,
        None => return false,
    };

    // Signal 1: leading cell is non-numeric.
    if first
        .first()
        .map(|f| f.parse::<f64>().is_err())
        .unwrap_or(false)
    {
        return true;
    }

    // Signal 2: a non-numeric label atop an all-numeric column. One pass over
    // the cells, so a wide first row over many short rows costs the number of
    // cells, not width x rows.
    let label_col: Vec<bool> = first.iter().map(|c| c.parse::<f64>().is_err()).collect();
    if !label_col.contains(&true) {
        return false; // numeric header cells carry no signal
    }
    let mut numeric = vec![0usize; first.len()];
    let mut nonempty = vec![0usize; first.len()];
    for row in &records[1..] {
        for (col, v) in row.iter().take(first.len()).enumerate() {
            let v = v.trim();
            if !label_col[col] || v.is_empty() {
                continue;
            }
            nonempty[col] += 1;
            if v.parse::<f64>().is_ok() {
                numeric[col] += 1;
            }
        }
    }
    (0..first.len()).any(|col| label_col[col] && nonempty[col] > 0 && numeric[col] == nonempty[col])
}

fn sniff_delim(content: &str) -> char {
    let first = content.lines().next().unwrap_or("");
    let tabs = first.chars().filter(|&c| c == '\t').count();
    let commas = first.chars().filter(|&c| c == ',').count();
    if tabs >= commas {
        '\t'
    } else {
        ','
    }
}

// ── Parquet support ───────────────────────────────────────────────────────────

#[cfg(feature = "parquet")]
fn sniff_parquet(buf: &[u8]) -> bool {
    buf.len() >= 8 && &buf[..4] == b"PAR1" && &buf[buf.len() - 4..] == b"PAR1"
}

/// Read a parquet source, decoding only the columns listed in `project`.
///
/// Works for both `std::fs::File` (random-access, enables column-chunk skip)
/// and `bytes::Bytes` (stdin buffer).  An empty `project` slice reads every
/// column.
#[cfg(feature = "parquet")]
fn from_parquet_projected<R>(reader: R, project: &[ColSpec]) -> Result<DataTable, String>
where
    R: parquet::file::reader::ChunkReader + 'static,
{
    from_parquet_limited(reader, project, ParquetLimits::DEFAULT)
}

/// Most cells (rows times selected columns) read from a parquet file.
#[cfg(feature = "parquet")]
pub(crate) const PARQUET_CELL_LIMIT: u64 = 100_000_000;

/// Most bytes of cell text read from a parquet file, counted after each value
/// is turned into a string.
#[cfg(feature = "parquet")]
pub(crate) const PARQUET_TEXT_LIMIT: u64 = 2 << 30;

/// Upper bounds on what a parquet read may turn into strings. A parquet file
/// declares its own row count, and run-length or dictionary encoding can
/// describe millions of rows in a few bytes, so file size alone doesn't bound
/// memory use the way it does for CSV.
///
/// Columns whose type kuva can't show as text are not decoded at all (see
/// [`renders_as_text`]), and each decoded batch's memory is checked against
/// `batch_bytes`.
///
/// Known holes: the parquet crate allocates each page's declared uncompressed
/// size (up to 2 GiB, an i32 in the page header) before kuva sees any rows, and
/// a whole batch ([`PARQUET_BATCH_ROWS`] rows) is decoded before its size is
/// checked, so a crafted file can still cost that much memory briefly.
#[cfg(feature = "parquet")]
#[derive(Debug, Clone, Copy)]
struct ParquetLimits {
    cells: u64,
    text_bytes: u64,
    batch_bytes: usize,
}

/// Most memory one decoded batch of parquet rows may hold.
#[cfg(feature = "parquet")]
pub(crate) const PARQUET_BATCH_LIMIT: usize = 1 << 30;

/// Rows decoded per parquet batch. Smaller batches mean less is decoded
/// before each memory check.
#[cfg(feature = "parquet")]
const PARQUET_BATCH_ROWS: usize = 8192;

#[cfg(feature = "parquet")]
impl ParquetLimits {
    const DEFAULT: Self = Self {
        cells: PARQUET_CELL_LIMIT,
        text_bytes: PARQUET_TEXT_LIMIT,
        batch_bytes: PARQUET_BATCH_LIMIT,
    };

    /// `what` is "declares" for the up-front check and "has at least" for the
    /// running total.
    fn too_many_cells(&self, what: &str, rows: u64, cols: usize) -> String {
        format!(
            "parquet input {what} {rows} rows x {cols} selected columns, over the {} cell \
             limit. Select fewer columns, or filter or aggregate the data first.",
            self.cells
        )
    }
}

/// Can [`arrow_value_to_string`] show a value of this type? Numbers, booleans,
/// strings, dates, and dictionaries of those. Other columns (binary, nested
/// lists, structs and maps, timestamps, decimals) would only show as empty
/// cells, and binary and nested ones can decode to far more memory than the
/// file takes, so they are left out of the read and their cells are empty.
#[cfg(feature = "parquet")]
fn renders_as_text(dt: &arrow_schema::DataType) -> bool {
    use arrow_schema::DataType as D;
    match dt {
        D::Float32
        | D::Float64
        | D::Int8
        | D::Int16
        | D::Int32
        | D::Int64
        | D::UInt8
        | D::UInt16
        | D::UInt32
        | D::UInt64
        | D::Boolean
        | D::Utf8
        | D::LargeUtf8
        | D::Utf8View
        | D::Date32
        | D::Date64 => true,
        D::Dictionary(key, value) => key.is_dictionary_key_type() && renders_as_text(value),
        _ => false,
    }
}

/// Open a parquet reader that returns string columns as Utf8View. For
/// dictionary-encoded pages the views point into the dictionary buffer, so a
/// batch of repeated long strings costs 16 bytes per row instead of one copy
/// of the string per row.
#[cfg(feature = "parquet")]
fn parquet_reader_builder<R>(
    reader: R,
) -> Result<parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder<R>, String>
where
    R: parquet::file::reader::ChunkReader + 'static,
{
    use parquet::arrow::arrow_reader::{
        ArrowReaderMetadata, ArrowReaderOptions, ParquetRecordBatchReaderBuilder,
    };

    let file_meta = ArrowReaderMetadata::load(&reader, ArrowReaderOptions::new())
        .map_err(|e| format!("Cannot open parquet: {e}"))?;
    let view_schema = std::sync::Arc::new(arrow_schema::Schema::new_with_metadata(
        file_meta
            .schema()
            .fields()
            .iter()
            .map(|f| match f.data_type() {
                arrow_schema::DataType::Utf8 | arrow_schema::DataType::LargeUtf8 => {
                    std::sync::Arc::new(
                        f.as_ref()
                            .clone()
                            .with_data_type(arrow_schema::DataType::Utf8View),
                    )
                }
                _ => f.clone(),
            })
            .collect::<Vec<_>>(),
        file_meta.schema().metadata().clone(),
    ));
    let meta = ArrowReaderMetadata::try_new(
        file_meta.metadata().clone(),
        ArrowReaderOptions::new().with_schema(view_schema),
    )
    .map_err(|e| format!("Cannot open parquet: {e}"))?;
    Ok(ParquetRecordBatchReaderBuilder::new_with_metadata(
        reader, meta,
    ))
}

#[cfg(feature = "parquet")]
fn from_parquet_limited<R>(
    reader: R,
    project: &[ColSpec],
    limits: ParquetLimits,
) -> Result<DataTable, String>
where
    R: parquet::file::reader::ChunkReader + 'static,
{
    use parquet::arrow::ProjectionMask;

    let builder = parquet_reader_builder(reader)?;

    let arrow_schema = builder.schema().clone();
    let parquet_schema = builder.parquet_schema().clone();
    let fields = arrow_schema.fields();

    // Ranges/globs need the full schema to expand, so read every column when any is present
    // (the caller expands them against the returned header). Explicit specs still project.
    let read_all = project.is_empty()
        || project
            .iter()
            .any(|s| matches!(s, ColSpec::Range { .. } | ColSpec::Glob(_)));
    let (col_indices, header): (Vec<usize>, Vec<String>) = if read_all {
        (
            (0..fields.len()).collect(),
            fields.iter().map(|f| f.name().clone()).collect(),
        )
    } else {
        // Resolve specs to (col_index, name), then deduplicate by col_index
        // (first occurrence wins).  Duplicates arise when --x default=Index(0)
        // and --y includes the same column by name; Arrow's ProjectionMask is
        // idempotent but the batch column count would mismatch our header.
        let mut seen = std::collections::HashSet::new();
        let mut indices = Vec::with_capacity(project.len());
        let mut names = Vec::with_capacity(project.len());
        for spec in project {
            let (idx, name) = match spec {
                ColSpec::Index(i) => {
                    if *i >= fields.len() {
                        // Out of range: fall back to a column literally named by that number
                        // (e.g. a year column "2024"), matching the TSV/CSV path (issue #109).
                        let as_name = i.to_string();
                        match fields.iter().position(|f| f.name() == &as_name) {
                            Some(pos) => (pos, fields[pos].name().clone()),
                            None => {
                                return Err(format!(
                                    "Column index {i} out of range (file has {} columns)",
                                    fields.len()
                                ));
                            }
                        }
                    } else {
                        (*i, fields[*i].name().clone())
                    }
                }
                // Explicit `idx:`/`#`: a pure index, no name fallback.
                ColSpec::ForcedIndex(i) => {
                    if *i >= fields.len() {
                        return Err(format!(
                            "Column index {i} out of range (file has {} columns)",
                            fields.len()
                        ));
                    }
                    (*i, fields[*i].name().clone())
                }
                ColSpec::Name(n) => {
                    let idx = fields.iter().position(|f| f.name() == n).ok_or_else(|| {
                        format!(
                            "Column '{n}' not found in parquet file. Available: {}",
                            fields
                                .iter()
                                .map(|f| f.name().as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    })?;
                    (idx, n.clone())
                }
                // `read_all` above is true whenever a range/glob is present, so this branch
                // only runs for explicit single specs.
                ColSpec::Range { .. } | ColSpec::Glob(_) => {
                    unreachable!("ranges/globs force read_all")
                }
            };
            if seen.insert(idx) {
                indices.push(idx);
                names.push(name);
            }
        }
        // Sort by physical on-disk column index so the header order matches
        // the order Arrow returns columns in the projected batch.
        // ProjectionMask always delivers columns in on-disk order regardless
        // of the order specs were passed, so without this sort the header and
        // data rows would be misaligned for out-of-order requests.
        let mut pairs: Vec<(usize, String)> = indices.into_iter().zip(names).collect();
        pairs.sort_unstable_by_key(|(i, _)| *i);
        let col_indices: Vec<usize> = pairs.iter().map(|(i, _)| *i).collect();
        let header: Vec<String> = pairs.into_iter().map(|(_, n)| n).collect();
        (col_indices, header)
    };

    // Fast path: the reader reads each row group's declared row count, so a
    // file that declares too many rows is refused before anything is decoded.
    let declared_rows = builder
        .metadata()
        .row_groups()
        .iter()
        .fold(0u64, |acc, rg| {
            acc.saturating_add(u64::try_from(rg.num_rows()).unwrap_or(0))
        });
    let n_cols = col_indices.len().max(1);
    if declared_rows.saturating_mul(n_cols as u64) > limits.cells {
        return Err(limits.too_many_cells("declares", declared_rows, n_cols));
    }

    // Columns kuva can't show as text stay in the header as empty cells but
    // are not decoded. `slots[k]` is header column k's place in the batch.
    let mut decoded = Vec::with_capacity(col_indices.len());
    let slots: Vec<Option<usize>> = col_indices
        .iter()
        .map(|&i| {
            renders_as_text(fields[i].data_type()).then(|| {
                decoded.push(i);
                decoded.len() - 1
            })
        })
        .collect();

    let rows = if decoded.is_empty() {
        // Nothing to decode: one row of empty cells per declared row, which
        // the cell check above has already bounded.
        let n = usize::try_from(declared_rows).unwrap_or(usize::MAX);
        vec![vec![String::new(); slots.len()]; n]
    } else {
        let mask = ProjectionMask::roots(&parquet_schema, decoded);
        let batch_reader = builder
            .with_projection(mask)
            .with_batch_size(PARQUET_BATCH_ROWS)
            .build()
            .map_err(|e| format!("Cannot build parquet reader: {e}"))?;
        collect_parquet_rows(batch_reader, &slots, limits)?
    };

    Ok(DataTable {
        header: Some(std::sync::Arc::new(Header::new(header))),
        rows,
    })
}

/// Turn every batch into rows of strings, keeping running totals of cells and
/// text bytes so a file whose metadata under-reports its size still stops at
/// the limits. `slots` gives each output column's index in the batch, or
/// `None` for a column that was not decoded (an empty cell in every row).
#[cfg(feature = "parquet")]
fn collect_parquet_rows<I>(
    batches: I,
    slots: &[Option<usize>],
    limits: ParquetLimits,
) -> Result<Vec<Vec<String>>, String>
where
    I: IntoIterator<Item = Result<arrow_array::RecordBatch, arrow_schema::ArrowError>>,
{
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cells: u64 = 0;
    let mut text: u64 = 0;
    for batch_result in batches {
        let batch = batch_result.map_err(|e| format!("Failed to read parquet batch: {e}"))?;
        let mem = batch.get_array_memory_size();
        if mem > limits.batch_bytes {
            return Err(format!(
                "parquet input decodes to {mem} bytes for {} rows, over the {} byte limit \
                 for one batch. Select fewer columns, or filter or aggregate the data first.",
                batch.num_rows(),
                limits.batch_bytes
            ));
        }
        let n_rows = batch.num_rows();
        let n_cols = slots.len();
        cells = cells.saturating_add((n_rows as u64).saturating_mul(n_cols.max(1) as u64));
        if cells > limits.cells {
            return Err(limits.too_many_cells(
                "has at least",
                cells / n_cols.max(1) as u64,
                n_cols.max(1),
            ));
        }
        rows.reserve(n_rows);
        for ri in 0..n_rows {
            let mut row = Vec::with_capacity(n_cols);
            for slot in slots {
                let Some(ci) = *slot else {
                    row.push(String::new());
                    continue;
                };
                let col = batch.column(ci).as_ref();
                text = text.saturating_add(arrow_value_len(col, ri) as u64);
                if text > limits.text_bytes {
                    return Err(format!(
                        "parquet input has more than {} bytes of cell text, over the limit. \
                         Select fewer columns, or filter or aggregate the data first.",
                        limits.text_bytes
                    ));
                }
                row.push(arrow_value_to_string(col, ri));
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

/// Byte length of a string cell without copying it, so the text limit is
/// checked before the string is allocated. Other types format to short
/// strings and count as 0 here; they are bounded by the cell limit.
#[cfg(feature = "parquet")]
fn arrow_value_len(col: &dyn arrow_array::Array, i: usize) -> usize {
    use arrow_array::*;
    use arrow_schema::DataType;

    if col.is_null(i) {
        return 0;
    }
    match col.data_type() {
        DataType::Utf8View => col
            .as_any()
            .downcast_ref::<StringViewArray>()
            .map_or(0, |a| a.value(i).len()),
        DataType::Utf8 => col
            .as_any()
            .downcast_ref::<StringArray>()
            .map_or(0, |a| a.value(i).len()),
        DataType::LargeUtf8 => col
            .as_any()
            .downcast_ref::<LargeStringArray>()
            .map_or(0, |a| a.value(i).len()),
        DataType::Dictionary(key_dt, _) => {
            macro_rules! dict_len {
                ($K:ty) => {
                    col.as_any()
                        .downcast_ref::<DictionaryArray<$K>>()
                        .filter(|d| !d.keys().is_null(i))
                        .map_or(0, |d| {
                            arrow_value_len(d.values().as_ref(), d.keys().value(i) as usize)
                        })
                };
            }
            match key_dt.as_ref() {
                DataType::Int8 => dict_len!(types::Int8Type),
                DataType::Int16 => dict_len!(types::Int16Type),
                DataType::Int32 => dict_len!(types::Int32Type),
                DataType::Int64 => dict_len!(types::Int64Type),
                DataType::UInt8 => dict_len!(types::UInt8Type),
                DataType::UInt16 => dict_len!(types::UInt16Type),
                DataType::UInt32 => dict_len!(types::UInt32Type),
                DataType::UInt64 => dict_len!(types::UInt64Type),
                _ => 0,
            }
        }
        _ => 0,
    }
}

#[cfg(feature = "parquet")]
fn arrow_value_to_string(col: &dyn arrow_array::Array, i: usize) -> String {
    use arrow_array::*;
    use arrow_schema::DataType;

    if col.is_null(i) {
        return String::new();
    }

    macro_rules! prim {
        ($T:ty) => {
            col.as_any()
                .downcast_ref::<$T>()
                .map(|a| a.value(i).to_string())
                .unwrap_or_default()
        };
    }

    match col.data_type() {
        DataType::Float32 => prim!(Float32Array),
        DataType::Float64 => prim!(Float64Array),
        DataType::Int8 => prim!(Int8Array),
        DataType::Int16 => prim!(Int16Array),
        DataType::Int32 => prim!(Int32Array),
        DataType::Int64 => prim!(Int64Array),
        DataType::UInt8 => prim!(UInt8Array),
        DataType::UInt16 => prim!(UInt16Array),
        DataType::UInt32 => prim!(UInt32Array),
        DataType::UInt64 => prim!(UInt64Array),
        DataType::Boolean => col
            .as_any()
            .downcast_ref::<BooleanArray>()
            .map(|a| a.value(i).to_string())
            .unwrap_or_default(),
        DataType::Utf8 => col
            .as_any()
            .downcast_ref::<StringArray>()
            .map(|a| a.value(i).to_string())
            .unwrap_or_default(),
        DataType::LargeUtf8 => col
            .as_any()
            .downcast_ref::<LargeStringArray>()
            .map(|a| a.value(i).to_string())
            .unwrap_or_default(),
        DataType::Utf8View => col
            .as_any()
            .downcast_ref::<StringViewArray>()
            .map(|a| a.value(i).to_string())
            .unwrap_or_default(),
        DataType::Date32 => col
            .as_any()
            .downcast_ref::<Date32Array>()
            .and_then(|a| {
                let epoch = chrono::NaiveDate::from_ymd_opt(1970, 1, 1)?;
                epoch
                    .checked_add_signed(chrono::Duration::days(a.value(i) as i64))
                    .map(|d| d.to_string())
            })
            .unwrap_or_default(),
        DataType::Date64 => col
            .as_any()
            .downcast_ref::<Date64Array>()
            .and_then(|a| {
                chrono::DateTime::from_timestamp_millis(a.value(i))
                    .map(|dt| dt.date_naive().to_string())
            })
            .unwrap_or_default(),
        DataType::Dictionary(key_dt, _) => arrow_dict_to_string(col, i, key_dt),
        _ => String::new(),
    }
}

#[cfg(feature = "parquet")]
fn arrow_dict_to_string(
    col: &dyn arrow_array::Array,
    i: usize,
    key_dt: &arrow_schema::DataType,
) -> String {
    use arrow_array::*;
    use arrow_schema::DataType;

    macro_rules! dict_str {
        ($K:ty) => {{
            col.as_any()
                .downcast_ref::<DictionaryArray<$K>>()
                .and_then(|dict| {
                    if dict.keys().is_null(i) {
                        return Some(String::new());
                    }
                    let key = dict.keys().value(i) as usize;
                    let values = dict.values();
                    match values.data_type() {
                        DataType::Utf8 => values
                            .as_any()
                            .downcast_ref::<StringArray>()
                            .map(|s| s.value(key).to_string()),
                        DataType::LargeUtf8 => values
                            .as_any()
                            .downcast_ref::<LargeStringArray>()
                            .map(|s| s.value(key).to_string()),
                        _ => Some(arrow_value_to_string(values.as_ref(), key)),
                    }
                })
                .unwrap_or_default()
        }};
    }

    match key_dt {
        DataType::Int8 => dict_str!(types::Int8Type),
        DataType::Int16 => dict_str!(types::Int16Type),
        DataType::Int32 => dict_str!(types::Int32Type),
        DataType::Int64 => dict_str!(types::Int64Type),
        DataType::UInt8 => dict_str!(types::UInt8Type),
        DataType::UInt16 => dict_str!(types::UInt16Type),
        DataType::UInt32 => dict_str!(types::UInt32Type),
        DataType::UInt64 => dict_str!(types::UInt64Type),
        _ => String::new(),
    }
}

// ── Colormap helper (used by heatmap, hexbin, etc.) ──────────────────────────

/// Parse a colormap name string into a `ColorMap` enum.
/// Unrecognized names default to Viridis with a warning on stderr.
///
/// Accepted names (case-insensitive, hyphens or no separator both work):
/// viridis, inferno, magma, plasma, cividis, turbo, warm, cool, cubehelix,
/// blue-green, blue-purple, green-blue, orange-red, purple-blue, purple-blue-green,
/// purple-red, red-purple, yellow-green, yellow-green-blue, yellow-orange-brown,
/// yellow-orange-red, blues, greens, grayscale (grey/gray), oranges, purples, reds,
/// brown-green, pink-green, purple-green, purple-orange, red-blue, red-grey,
/// red-yellow-blue, red-yellow-green, spectral, rainbow, sinebow.
/// The set of cell values treated as "missing" by [`DataTable::col_f64_opt`]. An empty (or
/// whitespace-only) cell is ALWAYS missing; the token set adds named sentinels, matched
/// case-insensitively.
#[derive(Debug, Clone)]
pub struct NaSet {
    tokens: std::collections::HashSet<String>,
}

impl NaSet {
    /// The default NA tokens: `NA`, `NaN`, `null`, `N/A`, `.` (plus empty cells always).
    pub fn default_tokens() -> Self {
        Self::from_tokens(
            ["na", "nan", "null", "n/a", "."]
                .iter()
                .map(|s| s.to_string()),
        )
    }
    pub fn from_tokens(tokens: impl IntoIterator<Item = String>) -> Self {
        Self {
            tokens: tokens
                .into_iter()
                .map(|t| t.trim().to_ascii_lowercase())
                .collect(),
        }
    }
    pub fn is_na(&self, s: &str) -> bool {
        let t = s.trim();
        t.is_empty() || self.tokens.contains(&t.to_ascii_lowercase())
    }
}

/// Parse one cell into an optional number, NA-aware. Empty / NA-token cells become `None`; a
/// parsed value is clamped (`+inf`→max, `-inf`→min, finite outliers clipped) and anything still
/// non-finite becomes `None` (missing). A non-empty, non-NA, non-numeric cell is an error. Shared
/// by [`DataTable::col_f64_opt`] and the row-wise readers (parallel coords).
pub fn parse_cell_opt(
    s: &str,
    na: &NaSet,
    clamp: (Option<f64>, Option<f64>),
) -> Result<Option<f64>, String> {
    if na.is_na(s) {
        return Ok(None);
    }
    match s.parse::<f64>() {
        Ok(mut v) => {
            if let Some(mx) = clamp.1 {
                v = v.min(mx);
            }
            if let Some(mn) = clamp.0 {
                v = v.max(mn);
            }
            Ok(v.is_finite().then_some(v))
        }
        Err(_) => Err(format!("cannot parse '{s}' as a number")),
    }
}

/// How to handle missing values in selected numeric columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaStrategy {
    /// Drop any row that has a missing value in a selected column (default).
    Drop,
    /// Replace missing values with 0.
    Zero,
    /// Treat any missing value as a hard error (the pre-#108 behaviour).
    Error,
}

/// Resolve a missing-value strategy over a set of aligned numeric columns, returning the row
/// indices to keep. The caller uses these to filter every column (numeric and string) in lockstep,
/// building each numeric column as `col[i].unwrap_or(0.0)` (already `Some` under Drop/Error; filled
/// with 0 under Zero). For `Drop`, prints a one-line note to stderr when rows are removed.
pub fn apply_na(
    strategy: NaStrategy,
    cols: &[&[Option<f64>]],
    n: usize,
) -> Result<Vec<usize>, String> {
    match strategy {
        NaStrategy::Drop => {
            let keep: Vec<usize> = (0..n)
                .filter(|&i| cols.iter().all(|c| c[i].is_some()))
                .collect();
            let dropped = n - keep.len();
            if dropped > 0 {
                eprintln_safe!(
                    "note: dropped {dropped} row(s) with missing or non-finite values \
                     (use --na-strategy zero to keep them as 0, or error to fail)"
                );
            }
            Ok(keep)
        }
        NaStrategy::Zero => Ok((0..n).collect()),
        NaStrategy::Error => {
            for c in cols {
                if let Some(i) = c.iter().position(|v| v.is_none()) {
                    return Err(format!(
                        "Row {i}: missing value (use --na-strategy drop or zero to handle it)"
                    ));
                }
            }
            Ok((0..n).collect())
        }
    }
}

/// One named colormap the CLI accepts.
pub struct NamedColormap {
    /// Canonical name shown by `kuva palettes --colormaps`.
    pub name: &'static str,
    /// Other accepted spellings (ColorBrewer codes, unhyphenated forms).
    pub aliases: &'static [&'static str],
    /// Heading `kuva palettes` groups it under.
    pub group: &'static str,
    pub build: fn() -> kuva::plot::ColorMap,
}

macro_rules! cmap {
    ($name:literal, [$($alias:literal),*], $group:literal, $variant:ident) => {
        NamedColormap {
            name: $name,
            aliases: &[$($alias),*],
            group: $group,
            build: || kuva::plot::ColorMap::$variant,
        }
    };
}

/// Every `--colormap` name, in display order. `parse_colormap` and
/// `kuva palettes --colormaps` both read this table.
pub const NAMED_COLORMAPS: &[NamedColormap] = &[
    cmap!("viridis", [], "Sequential (perceptual)", Viridis),
    cmap!("inferno", [], "Sequential (perceptual)", Inferno),
    cmap!("magma", [], "Sequential (perceptual)", Magma),
    cmap!("plasma", [], "Sequential (perceptual)", Plasma),
    cmap!("cividis", [], "Sequential (perceptual)", Cividis),
    cmap!("turbo", [], "Sequential (perceptual)", Turbo),
    cmap!("warm", [], "Sequential (perceptual)", Warm),
    cmap!("cool", [], "Sequential (perceptual)", Cool),
    cmap!("cubehelix", [], "Sequential (perceptual)", Cubehelix),
    cmap!(
        "blue-green",
        ["bluegreen", "bugn"],
        "Sequential (ColorBrewer)",
        BlueGreen
    ),
    cmap!(
        "blue-purple",
        ["bluepurple", "bupu"],
        "Sequential (ColorBrewer)",
        BluePurple
    ),
    cmap!(
        "green-blue",
        ["greenblue", "gnbu"],
        "Sequential (ColorBrewer)",
        GreenBlue
    ),
    cmap!(
        "orange-red",
        ["orangered", "orrd"],
        "Sequential (ColorBrewer)",
        OrangeRed
    ),
    cmap!(
        "purple-blue-green",
        ["purplebluegreen", "purplebluegre", "pubugn"],
        "Sequential (ColorBrewer)",
        PurpleBlueGreen
    ),
    cmap!(
        "purple-blue",
        ["purpleblue", "pubu"],
        "Sequential (ColorBrewer)",
        PurpleBlue
    ),
    cmap!(
        "purple-red",
        ["purplered", "purd"],
        "Sequential (ColorBrewer)",
        PurpleRed
    ),
    cmap!(
        "red-purple",
        ["redpurple", "rdpu"],
        "Sequential (ColorBrewer)",
        RedPurple
    ),
    cmap!(
        "yellow-green-blue",
        ["yellowgreenblue", "ylgnbu"],
        "Sequential (ColorBrewer)",
        YellowGreenBlue
    ),
    cmap!(
        "yellow-green",
        ["yellowgreen", "ylgn"],
        "Sequential (ColorBrewer)",
        YellowGreen
    ),
    cmap!(
        "yellow-orange-brown",
        ["yelloworangebrown", "ylorb", "ylorbr"],
        "Sequential (ColorBrewer)",
        YellowOrangeBrown
    ),
    cmap!(
        "yellow-orange-red",
        ["yelloworangered", "ylord", "ylorrd"],
        "Sequential (ColorBrewer)",
        YellowOrangeRed
    ),
    cmap!("blues", [], "Sequential (single hue)", Blues),
    cmap!("greens", [], "Sequential (single hue)", Greens),
    cmap!(
        "grayscale",
        ["grey", "gray", "greys", "grays"],
        "Sequential (single hue)",
        Grayscale
    ),
    cmap!("oranges", [], "Sequential (single hue)", Oranges),
    cmap!("purples", [], "Sequential (single hue)", Purples),
    cmap!("reds", [], "Sequential (single hue)", Reds),
    cmap!(
        "brown-green",
        ["browngreen", "brbg"],
        "Diverging",
        BrownGreen
    ),
    cmap!("pink-green", ["pinkgreen", "piyg"], "Diverging", PinkGreen),
    cmap!(
        "purple-green",
        ["purplegreen", "prgn"],
        "Diverging",
        PurpleGreen
    ),
    cmap!(
        "purple-orange",
        ["purpleorange", "puor"],
        "Diverging",
        PurpleOrange
    ),
    cmap!("red-blue", ["redblue", "rdbu"], "Diverging", RedBlue),
    cmap!(
        "red-grey",
        ["red-gray", "redgrey", "redgray", "rdgy"],
        "Diverging",
        RedGrey
    ),
    cmap!(
        "red-yellow-blue",
        ["redyellowblue", "rdylbu"],
        "Diverging",
        RedYellowBlue
    ),
    cmap!(
        "red-yellow-green",
        ["redyellowgreen", "rdylgn"],
        "Diverging",
        RedYellowGreen
    ),
    cmap!("spectral", [], "Diverging", Spectral),
    cmap!("rainbow", [], "Cyclical", Rainbow),
    cmap!("sinebow", [], "Cyclical", Sinebow),
];

/// Look up a `--colormap` name (case-insensitive; `_` and `-` interchangeable).
pub fn colormap_from_name(name: &str) -> Option<kuva::plot::ColorMap> {
    let key = name.to_ascii_lowercase().replace('_', "-");
    NAMED_COLORMAPS
        .iter()
        .find(|c| c.name == key || c.aliases.contains(&key.as_str()))
        .map(|c| (c.build)())
}

pub fn parse_colormap(name: &str) -> kuva::plot::ColorMap {
    colormap_from_name(name).unwrap_or_else(|| {
        eprintln_safe!(
            "warning: unknown colormap '{name}', using viridis. \
            Run `kuva palettes --colormaps` to see the available names."
        );
        kuva::plot::ColorMap::Viridis
    })
}

#[cfg(test)]
mod na_tests {
    use super::*;

    fn table(content: &str) -> DataTable {
        DataTable::parse_str(content, None, HeaderMode::Header, Some(',')).unwrap()
    }

    #[test]
    fn na_set_matches_empty_and_tokens_case_insensitively() {
        let na = NaSet::default_tokens();
        assert!(na.is_na(""));
        assert!(na.is_na("  "));
        assert!(na.is_na("NA") && na.is_na("na") && na.is_na("nan"));
        assert!(na.is_na("null") && na.is_na("."));
        assert!(!na.is_na("0") && !na.is_na("3.5") && !na.is_na("foo"));
    }

    #[test]
    fn col_f64_opt_marks_missing_but_errors_on_real_garbage() {
        let t = table("x,y\n1,10\n2,\n3,NA\n");
        let ys = t
            .col_f64_opt(&ColSpec::Index(1), &NaSet::default_tokens(), (None, None))
            .unwrap();
        assert_eq!(ys, vec![Some(10.0), None, None]);
        // A non-NA, non-numeric cell is still a hard error.
        let bad = table("x,y\n1,10\n2,foo\n");
        assert!(bad
            .col_f64_opt(&ColSpec::Index(1), &NaSet::default_tokens(), (None, None))
            .is_err());
    }

    #[test]
    fn col_f64_opt_treats_non_finite_as_missing() {
        // inf / -inf / infinity parse to non-finite floats; treat them as missing (not real values)
        // so they can't corrupt axis ranges. (nan is already caught as an NA token.)
        let t = table("x,y\n1,inf\n2,-inf\n3,Infinity\n4,5\n");
        let ys = t
            .col_f64_opt(&ColSpec::Index(1), &NaSet::default_tokens(), (None, None))
            .unwrap();
        assert_eq!(ys, vec![None, None, None, Some(5.0)]);
    }

    #[test]
    fn col_f64_opt_clamp_maps_inf_and_clips_finite() {
        let t = table("x,y\n1,inf\n2,-inf\n3,500\n4,-7\n5,50\n");
        let na = NaSet::default_tokens();
        // clamp [0, 300]: +inf -> 300, -inf -> 0, 500 -> 300, -7 -> 0, 50 unchanged.
        let two_sided = t
            .col_f64_opt(&ColSpec::Index(1), &na, (Some(0.0), Some(300.0)))
            .unwrap();
        assert_eq!(
            two_sided,
            vec![Some(300.0), Some(0.0), Some(300.0), Some(0.0), Some(50.0)]
        );
        // Only a max bound: +inf -> 300, but -inf has no floor so stays non-finite -> missing.
        let max_only = t
            .col_f64_opt(&ColSpec::Index(1), &na, (None, Some(300.0)))
            .unwrap();
        assert_eq!(
            max_only,
            vec![Some(300.0), None, Some(300.0), Some(-7.0), Some(50.0)]
        );
    }

    #[test]
    fn apply_na_drop_keeps_rows_where_all_present() {
        let xs = vec![Some(1.0), None, Some(3.0), Some(4.0)];
        let ys = vec![Some(10.0), Some(20.0), None, Some(40.0)];
        let keep = apply_na(NaStrategy::Drop, &[&xs, &ys], 4).unwrap();
        assert_eq!(keep, vec![0, 3]); // rows 1 (x missing) and 2 (y missing) dropped
    }

    #[test]
    fn apply_na_zero_keeps_all_and_error_fails() {
        let xs = vec![Some(1.0), None];
        assert_eq!(apply_na(NaStrategy::Zero, &[&xs], 2).unwrap(), vec![0, 1]);
        assert!(apply_na(NaStrategy::Error, &[&xs], 2).is_err());
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;

    fn parse(content: &str, mode: HeaderMode) -> DataTable {
        DataTable::parse_str(content, None, mode, Some(',')).unwrap()
    }

    #[test]
    fn auto_detects_header_masked_by_numeric_key_column() {
        // issue #111: leading numeric column hid the header from the old
        // first-cell-only check.
        let t = parse("5,data\n0,1\n1,2\n", HeaderMode::Auto);
        assert_eq!(
            t.header.as_deref().map(|h| h.to_vec()),
            Some(vec!["5".into(), "data".into()])
        );
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn auto_detects_standard_header() {
        let t = parse("x,y\n1,2\n3,4\n", HeaderMode::Auto);
        assert_eq!(
            t.header.as_deref().map(|h| h.to_vec()),
            Some(vec!["x".into(), "y".into()])
        );
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn auto_detects_all_text_header() {
        // First cell non-numeric -> header, unchanged from the old behaviour.
        let t = parse(
            "country,region\nUSA,North\nCanada,North\n",
            HeaderMode::Auto,
        );
        assert_eq!(
            t.header.as_deref().map(|h| h.to_vec()),
            Some(vec!["country".into(), "region".into()])
        );
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn auto_keeps_numeric_headerless_data() {
        let t = parse("0,1\n1,2\n2,3\n", HeaderMode::Auto);
        assert_eq!(t.header.as_deref().map(|h| h.to_vec()), None);
        assert_eq!(t.rows.len(), 3);
    }

    #[test]
    fn auto_keeps_categorical_headerless_data() {
        // A text column that is text all the way down is not a header signal.
        let t = parse("1,foo\n2,bar\n3,baz\n", HeaderMode::Auto);
        assert_eq!(t.header.as_deref().map(|h| h.to_vec()), None);
        assert_eq!(t.rows.len(), 3);
    }

    #[test]
    fn force_header_on_all_numeric_row() {
        let t = parse("2024,2025\n1,2\n3,4\n", HeaderMode::Header);
        assert_eq!(
            t.header.as_deref().map(|h| h.to_vec()),
            Some(vec!["2024".into(), "2025".into()])
        );
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn force_no_header_on_header_looking_row() {
        let t = parse("x,y\n1,2\n", HeaderMode::NoHeader);
        assert_eq!(t.header.as_deref().map(|h| h.to_vec()), None);
        assert_eq!(t.rows.len(), 2);
    }

    #[test]
    fn single_row_numeric_is_data() {
        let t = parse("5,data\n", HeaderMode::Auto);
        // No data rows to compare against and the first cell is numeric, so the
        // lone row stays as data.
        assert_eq!(t.header.as_deref().map(|h| h.to_vec()), None);
        assert_eq!(t.rows.len(), 1);
    }
}

#[cfg(all(test, feature = "parquet"))]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Build a minimal two-column parquet in memory with `b` stored first on
    /// disk and `a` second, then return the raw bytes.
    fn make_parquet_b_then_a(b_val: f64, a_val: f64) -> Vec<u8> {
        use arrow_array::{Float64Array, RecordBatch};
        use arrow_schema::{DataType, Field, Schema};
        use parquet::arrow::ArrowWriter;

        let schema = Arc::new(Schema::new(vec![
            Field::new("b", DataType::Float64, false),
            Field::new("a", DataType::Float64, false),
        ]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![
                Arc::new(Float64Array::from(vec![b_val])),
                Arc::new(Float64Array::from(vec![a_val])),
            ],
        )
        .unwrap();
        let mut buf = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut buf, schema, None).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        buf
    }

    /// Regression test: requesting columns in reverse order from their on-disk
    /// layout must not silently swap the data.
    ///
    /// On-disk order: b (index 0), a (index 1).
    /// Requested order: a first, then b.
    /// Before the fix the header was built in request order ["a","b"] but the
    /// batch came back in on-disk order [b_data, a_data], so col_f64("a")
    /// returned b's value and vice-versa.
    #[test]
    fn test_parquet_column_order_not_swapped() {
        let bytes = make_parquet_b_then_a(99.0, 1.0);
        let tmp = std::env::temp_dir().join("kuva_col_order_test.parquet");
        std::fs::write(&tmp, &bytes).unwrap();

        let project = vec![
            ColSpec::Name("a".to_string()),
            ColSpec::Name("b".to_string()),
        ];
        let table = DataTable::parse(Some(&tmp), HeaderMode::Auto, None, &project).unwrap();
        std::fs::remove_file(&tmp).ok();

        let a = table.col_f64(&ColSpec::Name("a".to_string())).unwrap();
        let b = table.col_f64(&ColSpec::Name("b".to_string())).unwrap();

        assert_eq!(
            a,
            vec![1.0],
            "col 'a' returned b's value — on-disk order bug"
        );
        assert_eq!(
            b,
            vec![99.0],
            "col 'b' returned a's value — on-disk order bug"
        );
    }

    /// A parquet file with `rows` rows of one int column `n` and one string
    /// column `s` holding `text` in every row. The writer dictionary-encodes
    /// the repeated string, so the file stays small however long `text` is.
    fn make_repeated_parquet(rows: usize, text: &str) -> Vec<u8> {
        use arrow_array::{Int64Array, RecordBatch, StringArray};
        use arrow_schema::{DataType, Field, Schema};
        use parquet::arrow::ArrowWriter;

        let schema = Arc::new(Schema::new(vec![
            Field::new("n", DataType::Int64, false),
            Field::new("s", DataType::Utf8, false),
        ]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![
                Arc::new(Int64Array::from_iter_values(0..rows as i64)),
                Arc::new(StringArray::from_iter_values(std::iter::repeat_n(
                    text, rows,
                ))),
            ],
        )
        .unwrap();
        let mut buf = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut buf, schema, None).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        buf
    }

    const SMALL: ParquetLimits = ParquetLimits {
        cells: 1_000,
        text_bytes: 10_000,
        batch_bytes: PARQUET_BATCH_LIMIT,
    };

    #[test]
    fn parquet_under_limits_loads() {
        let bytes = make_repeated_parquet(100, "ab");
        let table = from_parquet_limited(bytes::Bytes::from(bytes), &[], SMALL).unwrap();
        assert_eq!(
            table.header.as_deref().map(|h| h.to_vec()),
            Some(vec!["n".to_string(), "s".to_string()])
        );
        assert_eq!(table.rows.len(), 100);
        assert_eq!(table.rows[99], vec!["99".to_string(), "ab".to_string()]);
    }

    #[test]
    fn parquet_declared_rows_over_cell_limit_is_refused() {
        // 600 rows x 2 columns = 1,200 cells, over the 1,000 limit.
        let bytes = make_repeated_parquet(600, "ab");
        let err = from_parquet_limited(bytes::Bytes::from(bytes.clone()), &[], SMALL).unwrap_err();
        assert!(err.contains("declares 600 rows x 2"), "{err}");
        assert!(err.contains("1000 cell limit"), "{err}");
        // Projecting one column halves the cell count, which then fits.
        let table = from_parquet_limited(
            bytes::Bytes::from(bytes),
            &[ColSpec::Name("n".to_string())],
            SMALL,
        )
        .unwrap();
        assert_eq!(table.rows.len(), 600);
    }

    /// The running total stops a read even when nothing was checked up front,
    /// as for a file whose metadata under-reports its rows.
    #[test]
    fn parquet_running_cell_total_stops_the_read() {
        let bytes = make_repeated_parquet(600, "ab");
        let reader = parquet_reader_builder(bytes::Bytes::from(bytes))
            .unwrap()
            .with_batch_size(100)
            .build()
            .unwrap();
        let err = collect_parquet_rows(reader, &[Some(0), Some(1)], SMALL).unwrap_err();
        assert!(err.contains("has at least 600 rows x 2"), "{err}");
    }

    #[test]
    fn parquet_text_limit_stops_the_read() {
        // 100 rows x 2 columns is under the cell limit, but 100 x 200 bytes of
        // text is over the 10,000 byte limit.
        let text = "x".repeat(200);
        let bytes = make_repeated_parquet(100, &text);
        let err = from_parquet_limited(bytes::Bytes::from(bytes), &[], SMALL).unwrap_err();
        assert!(err.contains("10000 bytes of cell text"), "{err}");
    }

    /// A dictionary-encoded string repeated in every row is read as views into
    /// the dictionary, not copied per row inside the batch.
    #[test]
    fn parquet_repeated_strings_are_not_copied_per_row() {
        let rows = 4_096;
        let text = "x".repeat(10_000);
        let bytes = make_repeated_parquet(rows, &text);
        assert!(bytes.len() < 200_000, "file is {} bytes", bytes.len());
        let mut reader = parquet_reader_builder(bytes::Bytes::from(bytes))
            .unwrap()
            .with_batch_size(rows)
            .build()
            .unwrap();
        let batch = reader.next().unwrap().unwrap();
        assert_eq!(batch.num_rows(), rows);
        // Copied per row this would be about 41 MB.
        let mem = batch.column(1).get_array_memory_size();
        assert!(mem < 1_000_000, "string column holds {mem} bytes");
        assert_eq!(
            arrow_value_to_string(batch.column(1).as_ref(), rows - 1),
            text
        );
    }

    fn write_parquet(batch: arrow_array::RecordBatch, dictionary: bool) -> Vec<u8> {
        use parquet::arrow::ArrowWriter;
        use parquet::file::properties::WriterProperties;
        let props = WriterProperties::builder()
            .set_dictionary_enabled(dictionary)
            .build();
        let mut buf = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut buf, batch.schema(), Some(props)).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        buf
    }

    /// Finding 01YA49Wg: binary and nested columns were decoded in full and
    /// then shown as empty cells, outside both limits. A dictionary-encoded
    /// binary value repeated in every row decodes to a copy per row, and a
    /// list column decodes every element. These columns are now left out of
    /// the read: with a 1 MB batch limit, decoding either would be refused.
    #[test]
    fn parquet_binary_and_nested_columns_are_not_decoded() {
        use arrow_array::builder::{Int64Builder, ListBuilder};
        use arrow_array::{Array, BinaryArray, Int64Array, LargeBinaryArray, RecordBatch};
        use arrow_schema::{DataType, Field, Schema};

        let rows = 2_048;
        let blob = vec![7u8; 10_000];
        let mut list = ListBuilder::new(Int64Builder::new());
        for r in 0..rows {
            // One long row, the rest empty: 200,000 elements.
            if r == 0 {
                list.values().append_slice(&vec![1; 200_000]);
            }
            list.append(true);
        }
        let list = list.finish();
        let schema = Arc::new(Schema::new(vec![
            Field::new("n", DataType::Int64, false),
            Field::new("bin", DataType::Binary, false),
            Field::new("large", DataType::LargeBinary, false),
            Field::new("list", list.data_type().clone(), true),
        ]));
        let batch = RecordBatch::try_new(
            schema,
            vec![
                Arc::new(Int64Array::from_iter_values(0..rows as i64)),
                Arc::new(BinaryArray::from_iter_values(std::iter::repeat_n(
                    blob.as_slice(),
                    rows,
                ))),
                Arc::new(LargeBinaryArray::from_iter_values(std::iter::repeat_n(
                    blob.as_slice(),
                    rows,
                ))),
                Arc::new(list),
            ],
        )
        .unwrap();
        let bytes = write_parquet(batch, true);
        assert!(bytes.len() < 500_000, "file is {} bytes", bytes.len());

        let limits = ParquetLimits {
            cells: 100_000,
            text_bytes: 1 << 20,
            batch_bytes: 1 << 20,
        };
        for project in [
            vec![],
            vec![ColSpec::Name("bin".into()), ColSpec::Name("n".into())],
        ] {
            let table =
                from_parquet_limited(bytes::Bytes::from(bytes.clone()), &project, limits).unwrap();
            assert_eq!(table.rows.len(), rows);
            let last = &table.rows[rows - 1];
            assert!(last.contains(&(rows - 1).to_string()), "{last:?}");
            assert!(
                last.iter().filter(|c| c.is_empty()).count() >= 1,
                "{last:?}"
            );
        }

        // A file of only such columns gives one empty row per row.
        let only_bin = RecordBatch::try_new(
            Arc::new(Schema::new(vec![Field::new(
                "bin",
                DataType::Binary,
                false,
            )])),
            vec![Arc::new(BinaryArray::from_iter_values(
                std::iter::repeat_n(blob.as_slice(), rows),
            ))],
        )
        .unwrap();
        let table = from_parquet_limited(
            bytes::Bytes::from(write_parquet(only_bin, true)),
            &[],
            limits,
        )
        .unwrap();
        assert_eq!(table.rows, vec![vec![String::new()]; rows]);
    }

    /// Plain-encoded strings decode to a copy of every value, which the
    /// per-batch memory check catches before the rows are turned into text.
    #[test]
    fn parquet_batch_memory_limit_stops_the_read() {
        let text = "x".repeat(1_000);
        let batch = {
            use arrow_array::{RecordBatch, StringArray};
            use arrow_schema::{DataType, Field, Schema};
            RecordBatch::try_new(
                Arc::new(Schema::new(vec![Field::new("s", DataType::Utf8, false)])),
                vec![Arc::new(StringArray::from_iter_values(
                    std::iter::repeat_n(text.as_str(), 4_096),
                ))],
            )
            .unwrap()
        };
        let bytes = write_parquet(batch, false);
        let limits = ParquetLimits {
            cells: 100_000,
            text_bytes: 1 << 30,
            batch_bytes: 1 << 20,
        };
        let err = from_parquet_limited(bytes::Bytes::from(bytes.clone()), &[], limits).unwrap_err();
        assert!(
            err.contains("over the 1048576 byte limit for one batch"),
            "{err}"
        );
        let table = from_parquet_limited(
            bytes::Bytes::from(bytes),
            &[],
            ParquetLimits {
                batch_bytes: 64 << 20,
                ..limits
            },
        )
        .unwrap();
        assert_eq!(table.rows.len(), 4_096);
    }
}

// ── Issue #109: all-numeric column names ────────────────────────────────────────
// `--x 2024` parses to `ColSpec::Index(2024)`; when that index is out of range and a
// header column is literally named "2024", resolve to that column. Not parquet-gated,
// so this runs on every test build.
#[cfg(test)]
mod colspec_tests {
    use super::*;

    fn headered(content: &str) -> DataTable {
        DataTable::parse_str(content, None, HeaderMode::Header, Some(',')).unwrap()
    }

    #[test]
    fn numeric_name_out_of_range_resolves_to_header_column() {
        let t = headered("gene,2023,2024\nBRCA,5,9\nTP53,6,10\n");
        // Index 2024 is way out of range -> falls back to the column named "2024".
        let idx = t.resolve(&ColSpec::Index(2024)).unwrap();
        assert_eq!(idx, 2);
        assert_eq!(t.col_f64(&ColSpec::Index(2024)).unwrap(), vec![9.0, 10.0]);
        assert_eq!(t.col_f64(&ColSpec::Index(2023)).unwrap(), vec![5.0, 6.0]);
        // Display name reflects the header label, not "col_2024".
        assert_eq!(t.col_display_name(&ColSpec::Index(2024)), "2024");
    }

    #[test]
    fn in_range_index_is_untouched_by_numeric_name_fallback() {
        // Header cells are themselves numbers, but an in-range index must still mean the index.
        let t = headered("10,11,12\n1,2,3\n");
        assert_eq!(t.resolve(&ColSpec::Index(0)).unwrap(), 0); // NOT a name lookup
        assert_eq!(t.col_f64(&ColSpec::Index(0)).unwrap(), vec![1.0]);
        // Index 1 is in range -> stays index 1 (the "11" column), not a name lookup.
        assert_eq!(t.resolve(&ColSpec::Index(1)).unwrap(), 1);
        assert_eq!(t.col_f64(&ColSpec::Index(1)).unwrap(), vec![2.0]);
    }

    #[test]
    fn out_of_range_numeric_with_no_matching_name_still_errors() {
        let t = headered("gene,value\nBRCA,5\n");
        // No column named "7" and index 7 is out of range -> the later lookup errors.
        assert!(t.col_f64(&ColSpec::Index(7)).is_err());
    }

    #[test]
    fn colspec_parses_all_digit_string_as_index() {
        // Documents the parse behaviour the resolve() fallback compensates for.
        assert!(matches!(
            "2024".parse::<ColSpec>(),
            Ok(ColSpec::Index(2024))
        ));
        assert!(matches!("gene".parse::<ColSpec>(), Ok(ColSpec::Name(_))));
    }

    // ── Explicit prefixes: name:/col: force a name, idx:/index:/# force an index ─────

    #[test]
    fn prefixes_parse_to_the_right_variant() {
        assert!(matches!(
            "idx:2".parse::<ColSpec>(),
            Ok(ColSpec::ForcedIndex(2))
        ));
        assert!(matches!(
            "index:5".parse::<ColSpec>(),
            Ok(ColSpec::ForcedIndex(5))
        ));
        assert!(matches!(
            "#7".parse::<ColSpec>(),
            Ok(ColSpec::ForcedIndex(7))
        ));
        // name:/col: force a Name even for an all-digit body.
        assert!(matches!(
            "name:2024".parse::<ColSpec>(),
            Ok(ColSpec::Name(n)) if n == "2024"
        ));
        assert!(matches!(
            "col:1".parse::<ColSpec>(),
            Ok(ColSpec::Name(n)) if n == "1"
        ));
        // A non-numeric body after idx: is an error.
        assert!("idx:abc".parse::<ColSpec>().is_err());
        // name: can carry a literal name that itself contains a colon.
        assert!(matches!(
            "name:idx:2".parse::<ColSpec>(),
            Ok(ColSpec::Name(n)) if n == "idx:2"
        ));
    }

    #[test]
    fn forced_name_selects_a_small_in_range_numeric_column() {
        // Columns literally named "30","10","20" at indices 0,1,2. The whole point of the
        // escape hatch: select the column NAMED "10" (index 1), not index 10.
        let t = headered("30,10,20\n1,7,4\n2,8,5\n");
        let name10 = "name:10".parse::<ColSpec>().unwrap();
        assert_eq!(t.resolve(&name10).unwrap(), 1);
        assert_eq!(t.col_f64(&name10).unwrap(), vec![7.0, 8.0]);
        assert_eq!(t.col_display_name(&name10), "10");
    }

    #[test]
    fn forced_index_is_pure_and_never_falls_back_to_a_name() {
        let t = headered("gene,2024\nBRCA,9\n");
        // Bare 2024 -> heuristic -> the "2024" column (index 1).
        assert_eq!(t.resolve(&ColSpec::Index(2024)).unwrap(), 1);
        // idx:2024 -> pure index 2024 -> out of range -> hard error, no name rescue.
        let forced = "idx:2024".parse::<ColSpec>().unwrap();
        assert_eq!(t.resolve(&forced).unwrap(), 2024);
        assert!(t.col_f64(&forced).is_err());
    }

    // ── Ranges and globs (issue #109) ───────────────────────────────────────

    fn idxs(t: &DataTable, spec: &str) -> Vec<usize> {
        let cs: Vec<ColSpec> = spec.split(' ').map(|s| s.parse().unwrap()).collect();
        t.expand_columns(&cs)
            .unwrap()
            .iter()
            .map(|c| t.resolve(c).unwrap())
            .collect()
    }

    #[test]
    fn range_parses_all_forms() {
        assert!(matches!(
            "2..5".parse::<ColSpec>(),
            Ok(ColSpec::Range {
                start: Some(2),
                end: Some(5),
                inclusive: false
            })
        ));
        assert!(matches!(
            "2..=5".parse::<ColSpec>(),
            Ok(ColSpec::Range {
                start: Some(2),
                end: Some(5),
                inclusive: true
            })
        ));
        assert!(matches!(
            "3..".parse::<ColSpec>(),
            Ok(ColSpec::Range {
                start: Some(3),
                end: None,
                ..
            })
        ));
        assert!(matches!(
            "..4".parse::<ColSpec>(),
            Ok(ColSpec::Range {
                start: None,
                end: Some(4),
                ..
            })
        ));
        assert!(matches!("y*".parse::<ColSpec>(), Ok(ColSpec::Glob(_))));
    }

    #[test]
    fn expand_ranges() {
        let t = headered("a,b,c,d,e\n1,2,3,4,5\n");
        assert_eq!(idxs(&t, "1..4"), vec![1, 2, 3]); // exclusive
        assert_eq!(idxs(&t, "1..=3"), vec![1, 2, 3]); // inclusive
        assert_eq!(idxs(&t, "3.."), vec![3, 4]); // to last
        assert_eq!(idxs(&t, "..2"), vec![0, 1]); // from start
        assert_eq!(idxs(&t, ".."), vec![0, 1, 2, 3, 4]); // all
                                                         // Out-of-range end is clamped to the column count.
        assert_eq!(idxs(&t, "3..99"), vec![3, 4]);
    }

    #[test]
    fn expand_globs() {
        let t = headered("cat,sum_A,sum_B,y1,y2,tot_A\n0,1,2,3,4,5\n");
        assert_eq!(idxs(&t, "sum_*"), vec![1, 2]); // prefix
        assert_eq!(idxs(&t, "*_A"), vec![1, 5]); // suffix
        assert_eq!(idxs(&t, "y*"), vec![3, 4]); // prefix
    }

    #[test]
    fn expand_mixes_and_dedupes() {
        let t = headered("a,b,c,d\n1,2,3,4\n");
        // Single + range with an overlap: b appears once.
        assert_eq!(idxs(&t, "b 1..3"), vec![1, 2]);
    }

    #[test]
    fn glob_with_no_match_errors() {
        let t = headered("a,b,c\n1,2,3\n");
        let cs = vec!["zzz*".parse::<ColSpec>().unwrap()];
        assert!(t.expand_columns(&cs).is_err());
    }

    #[test]
    fn range_glob_invalid_for_single_column() {
        let t = headered("a,b,c\n1,2,3\n");
        assert!(t.resolve(&"1..3".parse::<ColSpec>().unwrap()).is_err());
        assert!(t.resolve(&"a*".parse::<ColSpec>().unwrap()).is_err());
    }

    #[test]
    fn glob_match_forms() {
        assert!(glob_match("sum_*", "sum_A"));
        assert!(!glob_match("sum_*", "tot_A"));
        assert!(glob_match("*_A", "sum_A"));
        assert!(glob_match("*sum*", "x_sum_y"));
        assert!(glob_match("a*c", "abc"));
        assert!(glob_match("a*c", "axxxc"));
        assert!(!glob_match("a*c", "abd"));
        assert!(glob_match("exact", "exact"));
        assert!(!glob_match("exact", "exacts"));
    }
}

#[cfg(test)]
mod pivot_limit_tests {
    use super::{check_pivot_cells, CELL_LIMIT};

    #[test]
    fn the_cell_limit_is_inclusive_and_overflow_safe() {
        assert!(check_pivot_cells("t", 1000, "r", 1000, "c").is_ok());
        assert_eq!(1000 * 1000, CELL_LIMIT);
        let err = check_pivot_cells("t", 1000, "r", 1001, "c").unwrap_err();
        assert!(err.contains("1000 x 1001"), "{err}");
        // A product that overflows usize is refused, not wrapped.
        assert!(check_pivot_cells("t", usize::MAX, "r", 2, "c").is_err());
        assert!(check_pivot_cells("t", 0, "r", usize::MAX, "c").is_ok());
    }
}

#[cfg(test)]
mod header_detect_tests {
    use super::detect_header;

    /// The nested-loop version `detect_header` replaced, kept to check the
    /// one-pass version gives the same answer.
    fn reference(records: &[Vec<String>]) -> bool {
        let Some(first) = records.first() else {
            return false;
        };
        if first
            .first()
            .map(|f| f.parse::<f64>().is_err())
            .unwrap_or(false)
        {
            return true;
        }
        for (col, cell) in first.iter().enumerate() {
            if cell.parse::<f64>().is_ok() {
                continue;
            }
            let (mut numeric, mut nonempty) = (0, 0);
            for row in &records[1..] {
                if let Some(v) = row.get(col) {
                    let v = v.trim();
                    if v.is_empty() {
                        continue;
                    }
                    nonempty += 1;
                    if v.parse::<f64>().is_ok() {
                        numeric += 1;
                    }
                }
            }
            if nonempty > 0 && numeric == nonempty {
                return true;
            }
        }
        false
    }

    #[test]
    fn one_pass_detection_matches_the_nested_loop() {
        // Every table of up to 3 rows of 0-3 cells drawn from these values.
        let cells = ["1", "x", "", " 2 "];
        let mut rows: Vec<Vec<String>> = vec![vec![]];
        for len in 1..=3 {
            let mut next = Vec::new();
            for r in rows.iter().filter(|r| r.len() == len - 1) {
                for c in cells {
                    let mut r = r.clone();
                    r.push(c.to_string());
                    next.push(r);
                }
            }
            rows.extend(next);
        }
        let mut checked = 0;
        let mut headers = 0;
        for a in &rows {
            for b in &rows {
                for c in &rows {
                    for n in 1..=3 {
                        let table: Vec<Vec<String>> =
                            [a, b, c][..n].iter().map(|r| r.to_vec()).collect();
                        let got = detect_header(&table);
                        assert_eq!(got, reference(&table), "{table:?}");
                        checked += 1;
                        headers += usize::from(got);
                    }
                }
            }
        }
        // Both answers occur often, so the comparison means something.
        assert!(
            headers > checked / 10 && headers < checked * 9 / 10,
            "{headers}/{checked}"
        );
        assert!(!detect_header(&[]));
    }

    #[test]
    fn wide_first_row_over_short_rows_is_linear() {
        // 200 000 columns in the first row (numeric first cell, so the quick
        // check doesn't decide) and 200 000 one-cell rows. The nested loop
        // made 4 x 10^10 lookups (minutes); one pass takes about a second.
        let n = 200_000;
        let mut first = vec!["1".to_string()];
        first.extend(std::iter::repeat_n("x".to_string(), n - 1));
        let mut records = vec![first];
        records.extend(std::iter::repeat_n(vec!["2".to_string()], n));
        let t = std::time::Instant::now();
        assert!(!detect_header(&records));
        assert!(t.elapsed().as_secs() < 30, "{:?}", t.elapsed());
    }
}

/// Parse a `--bandwidth` value: a finite number above zero. A negative one
/// used to reach the KDE and panic.
pub fn parse_bandwidth(s: &str) -> Result<f64, String> {
    match s.parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(v),
        Ok(_) => Err(format!("must be a finite number above 0, got '{s}'")),
        Err(_) => Err(format!("'{s}' is not a number")),
    }
}

#[cfg(test)]
mod expand_tests {
    use super::*;

    /// The expansion as it was before selectors were de-duplicated and ranges skipped taken
    /// columns: every selector walks its whole range or the whole header.
    fn expand_reference(t: &DataTable, cols: &[ColSpec]) -> Result<Vec<ColSpec>, String> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let ncols = t.n_cols();
        for col in cols {
            let idxs: Vec<usize> = match col {
                ColSpec::Range {
                    start,
                    end,
                    inclusive,
                } => {
                    let lo = start.unwrap_or(0);
                    let hi = match end {
                        Some(e) if *inclusive => e.saturating_add(1),
                        Some(e) => *e,
                        None => ncols,
                    }
                    .min(ncols);
                    if lo >= hi {
                        return Err("range".into());
                    }
                    (lo..hi).collect()
                }
                ColSpec::Glob(p) => {
                    let h = t.header.as_ref().unwrap();
                    let v: Vec<usize> = (0..h.len()).filter(|&i| glob_match(p, &h[i])).collect();
                    if v.is_empty() {
                        return Err("glob".into());
                    }
                    v
                }
                other => vec![t.resolve(other)?],
            };
            for i in idxs {
                if seen.insert(i) {
                    out.push(ColSpec::ForcedIndex(i));
                }
            }
        }
        Ok(out)
    }

    fn wide_table(ncols: usize) -> DataTable {
        let names: Vec<String> = (0..ncols)
            .map(|i| format!("{}{}", ["a", "b", "ab"][i % 3], i % 7))
            .collect();
        DataTable {
            header: Some(std::sync::Arc::new(Header::new(names))),
            rows: vec![vec!["1".to_string(); ncols]],
        }
    }

    #[test]
    fn expansion_matches_the_full_scan_on_random_selector_lists() {
        let t = wide_table(23);
        let globs = ["a*", "*b*", "ab3", "*5", "b*", "*", "zz*"];
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut rnd = |n: u64| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) % n) as usize
        };
        let mut errors = 0;
        for _ in 0..4000 {
            let len = 1 + rnd(8);
            let sel: Vec<ColSpec> = (0..len)
                .map(|_| match rnd(6) {
                    0 | 1 => {
                        let a = rnd(26);
                        let b = rnd(26);
                        ColSpec::Range {
                            start: (rnd(4) != 0).then_some(a),
                            end: (rnd(4) != 0).then_some(b),
                            inclusive: rnd(2) == 0,
                        }
                    }
                    2 => ColSpec::Glob(globs[rnd(globs.len() as u64)].to_string()),
                    3 => ColSpec::ForcedIndex(rnd(30)),
                    4 => ColSpec::Index(rnd(30)),
                    _ => ColSpec::Name(format!("b{}", rnd(9))),
                })
                .collect();
            let got = t.expand_columns(&sel);
            let want = expand_reference(&t, &sel);
            assert_eq!(got.is_ok(), want.is_ok(), "{sel:?}: {got:?} vs {want:?}");
            match (got, want) {
                (Ok(g), Ok(w)) => assert_eq!(g, w, "{sel:?}"),
                _ => errors += 1,
            }
        }
        // Both outcomes are exercised.
        assert!(errors > 100 && errors < 3900, "{errors} errors");
    }

    #[test]
    fn many_all_column_selectors_over_a_wide_header_expand_quickly() {
        let n = 200_000;
        let t = wide_table(n);
        // 20,000 repeats of one range and one glob, plus distinct globs that all match column
        // 0, after every column is selected.
        let mut sel = Vec::new();
        for _ in 0..20_000 {
            sel.push(ColSpec::Range {
                start: None,
                end: None,
                inclusive: false,
            });
            sel.push(ColSpec::Glob("*".into()));
        }
        for k in 0..20_000 {
            sel.push(ColSpec::Glob(format!("a{}", "*".repeat(k % 50 + 1))));
            sel.push(ColSpec::Range {
                start: Some(k),
                end: None,
                inclusive: false,
            });
        }
        let start = std::time::Instant::now();
        let out = t.expand_columns(&sel).unwrap();
        assert_eq!(out.len(), n);
        assert!(out
            .iter()
            .enumerate()
            .all(|(i, c)| *c == ColSpec::ForcedIndex(i)));
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn globs_past_the_scan_budget_are_refused() {
        // Each glob matches only the last column, so none can stop early. A small budget
        // keeps the test fast; the real one is the same code with MAX_GLOB_SCAN_CELLS.
        let n = 1_000;
        let mut names: Vec<String> = (0..n).map(|i| format!("c{i}")).collect();
        names[n - 1] = "last".into();
        let t = DataTable {
            header: Some(std::sync::Arc::new(Header::new(names))),
            rows: vec![],
        };
        let budget = 50_000;
        let per = budget / n;
        let globs = |k: usize| -> Vec<ColSpec> {
            (0..k)
                .map(|i| ColSpec::Glob(format!("{}last", "*".repeat(i + 1))))
                .collect()
        };
        assert_eq!(
            t.expand_columns_within(&globs(per), budget).unwrap().len(),
            1
        );
        let err = t
            .expand_columns_within(&globs(per + 1), budget)
            .unwrap_err();
        assert!(err.contains("header comparisons"), "{err}");
    }

    #[test]
    fn repeated_globs_are_matched_once() {
        // 100 copies of a glob that matches only the last of 1,000 columns: one scan of
        // the header, well inside a budget that 100 scans would exceed.
        let mut names: Vec<String> = (0..1_000).map(|i| format!("c{i}")).collect();
        names[999] = "last".into();
        let t = DataTable {
            header: Some(std::sync::Arc::new(Header::new(names))),
            rows: vec![],
        };
        let sel = vec![ColSpec::Glob("la*".into()); 100];
        let out = t.expand_columns_within(&sel, 50_000).unwrap();
        assert_eq!(out, vec![ColSpec::ForcedIndex(999)]);
    }

    #[test]
    fn groups_share_the_header_and_resolve_names() {
        let t = DataTable::parse_str("k,v\na,1\nb,2\na,3\n", None, HeaderMode::Header, Some(','))
            .unwrap();
        let groups = t.group_by(&ColSpec::Name("k".into())).unwrap();
        assert_eq!(groups.len(), 2);
        let h = t.header.as_ref().unwrap();
        for (_, g) in &groups {
            assert!(std::sync::Arc::ptr_eq(h, g.header.as_ref().unwrap()));
        }
        assert_eq!(
            groups[0].1.col_f64(&ColSpec::Name("v".into())).unwrap(),
            vec![1.0, 3.0]
        );
        // The first of two columns with the same name is the one selected.
        let d = DataTable::parse_str("x,x\n1,2\n", None, HeaderMode::Header, Some(',')).unwrap();
        assert_eq!(d.resolve(&ColSpec::Name("x".into())).unwrap(), 0);
    }
}
