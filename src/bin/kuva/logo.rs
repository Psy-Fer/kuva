use std::io::Read;
use std::path::PathBuf;

use clap::Args;

use kuva::plot::logo::{
    detect_orientation, Alphabet, LogoUnits, MatrixOrientation, PalettePreset, SequenceLogo,
};
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

use crate::layout_args::{apply_axis_args, apply_base_args, AxisArgs, BaseArgs};
use crate::output::write_output;

/// Sequence logo — stacked-letter plot of a PWM or aligned FASTA set.
#[derive(Args, Debug)]
pub struct LogoArgs {
    /// Input file. Extensions .fa/.fasta/.aln = FASTA; .csv/.tsv/.txt = matrix.
    /// Pass "-" or omit to read from stdin.
    pub input: Option<PathBuf>,

    /// Force input interpretation regardless of extension.
    #[arg(long, value_parser = ["matrix", "fasta"])]
    pub from: Option<String>,

    /// Alphabet: dna, rna, protein, or a raw letter string for custom alphabets
    /// (e.g. --alphabet MHUL for methylation states). Custom letters are
    /// uppercased and repeats dropped, so `Mm` is the one letter M.
    #[arg(long, default_value = "dna")]
    pub alphabet: String,

    /// Y-axis units: bits (default), probability, or frequency.
    #[arg(long, value_parser = ["bits", "probability", "frequency"], default_value = "bits")]
    pub units: String,

    /// Per-letter color overrides, comma-separated. Example:
    /// --colors "A=#00CC00,C=#0000CC,G=#FFB300,T=#CC0000".
    #[arg(long)]
    pub colors: Option<String>,

    /// Starting position label (default: 1). Position 1 is displayed as this value.
    #[arg(long, default_value_t = 1)]
    pub start: i64,

    /// Positions per line: wrap a long logo onto stacked rows sharing one y
    /// scale and legend. Default: one line up to 80 positions, then 50 per line
    /// (unless --width is set, which keeps one line).
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub per_line: Option<u32>,

    /// Reverse-complement the motif (nucleic alphabets only).
    #[arg(long)]
    pub reverse_complement: bool,

    /// Show the consensus-letter row below the plot.
    #[arg(long)]
    pub consensus: bool,

    /// Consensus threshold — letters above this fraction render uppercase (default: 0.5).
    #[arg(long, default_value_t = 0.5)]
    pub consensus_threshold: f64,

    /// Treat lowercase input as soft-masked (gaps) instead of uppercasing.
    #[arg(long)]
    pub respect_case: bool,

    /// Include gap characters as their own column instead of excluding them.
    #[arg(long)]
    pub include_gaps: bool,

    /// Skip Schneider's small-sample correction (FASTA input only, bits mode).
    #[arg(long)]
    pub no_correction: bool,

    /// Matrix orientation: rows=positions×cols=letters (WebLogo/MEME) or
    /// rows=letters×cols=positions (JASPAR). Autodetected from the header
    /// if omitted.
    #[arg(long, value_parser = ["rows", "cols"])]
    pub orientation: Option<String>,

    #[command(flatten)]
    pub base: BaseArgs,
    #[command(flatten)]
    pub axis: AxisArgs,
}

pub fn run(mut args: LogoArgs) -> Result<(), String> {
    let alphabet = parse_alphabet(&args.alphabet)?;
    let units = parse_units(&args.units);

    // `--palette` is repurposed for logo presets (classic, weblogo, shapely,
    // clustal, mono).  Take it out of BaseArgs so apply_base_args doesn't
    // try to interpret a preset name as a chrome palette.
    let preset = match args.base.palette.take() {
        Some(name) => parse_preset(&name)?,
        None => PalettePreset::default_for(&alphabet),
    };

    let content = read_input(args.input.as_deref())?;
    let mode = resolve_mode(args.from.as_deref(), args.input.as_deref(), &content);

    let is_matrix = matches!(mode, InputMode::Matrix);
    let mut logo = match mode {
        InputMode::Fasta => SequenceLogo::from_fasta_str(&content, alphabet.clone())?,
        InputMode::Matrix => build_from_matrix(&content, &alphabet, args.orientation.as_deref())?,
    };

    if is_matrix && (args.respect_case || args.include_gaps) {
        eprintln_safe!(
            "kuva logo: --respect-case / --include-gaps have no effect on matrix input \
             (case and gap information is already gone from a matrix)"
        );
    }

    logo = logo
        .with_preset(preset)
        .with_units(units)
        .with_start(args.start)
        .with_consensus_threshold(args.consensus_threshold);
    if args.consensus {
        logo = logo.with_consensus();
    }
    if args.respect_case {
        logo = logo.with_respect_case();
    }
    if args.include_gaps {
        logo = logo.with_include_gaps();
    }
    if args.no_correction {
        logo = logo.with_no_correction();
    }
    if let Some(n) = args.per_line {
        logo = logo.with_per_line(n as usize);
    }
    if args.reverse_complement {
        logo = logo.with_reverse_complement()?;
    }
    let overrides = match args.colors.as_deref() {
        Some(spec) => parse_color_overrides(spec)?,
        None => Vec::new(),
    };
    if !overrides.is_empty() {
        let mut palette = logo.palette.clone();
        palette.override_colors(overrides.iter().copied());
        logo = logo.with_palette(palette);
    }

    #[cfg(feature = "emit_code")]
    if args.base.emit_code {
        // Mirror the axis-label defaults the rendered layout gets below.
        if args.axis.y_label.is_none() {
            args.axis.y_label = Some(default_y_label(units).to_string());
        }
        if args.axis.x_label.is_none() {
            args.axis.x_label = Some("Position".to_string());
        }
        print!(
            "{}",
            crate::emit_code::assemble(
                &[
                    "kuva::plot::logo::SequenceLogo",
                    "kuva::plot::logo::Alphabet",
                    "kuva::plot::logo::LogoUnits",
                    "kuva::plot::logo::PalettePreset",
                ],
                "SequenceLogo",
                &[crate::emit_code::emit_sequence_logo(
                    &logo, preset, &overrides
                )],
                &args.base,
                Some(&args.axis),
                None,
            )
        );
        return Ok(());
    }

    let plots: Vec<Plot> = vec![logo.into()];
    let mut layout = Layout::auto_from_plots(&plots);
    layout = apply_base_args(layout, &args.base);
    layout = apply_axis_args(layout, &args.axis);
    if layout.y_label.is_none() {
        layout.y_label = Some(default_y_label(units).to_string());
    }
    if layout.x_label.is_none() {
        layout.x_label = Some("Position".to_string());
    }
    let scene = render_multiple(plots, layout);
    write_output(scene, &args.base)
}

// ── Input handling ──────────────────────────────────────────────────────────

enum InputMode {
    Fasta,
    Matrix,
}

fn resolve_mode(
    explicit: Option<&str>,
    path: Option<&std::path::Path>,
    content: &str,
) -> InputMode {
    if let Some(kind) = explicit {
        return match kind {
            "fasta" => InputMode::Fasta,
            _ => InputMode::Matrix,
        };
    }
    if let Some(p) = path {
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            match ext.to_ascii_lowercase().as_str() {
                "fa" | "fasta" | "fna" | "faa" | "aln" | "afa" => return InputMode::Fasta,
                "csv" | "tsv" | "txt" | "pwm" | "ppm" => return InputMode::Matrix,
                _ => {}
            }
        }
    }
    // Content sniff: a FASTA blob has a leading '>' on the first non-empty line.
    for line in content.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        return if t.starts_with('>') {
            InputMode::Fasta
        } else {
            InputMode::Matrix
        };
    }
    InputMode::Fasta
}

fn read_input(path: Option<&std::path::Path>) -> Result<String, String> {
    match path {
        Some(p) if p.to_str() != Some("-") => {
            std::fs::read_to_string(p).map_err(|e| format!("Cannot read {}: {e}", p.display()))
        }
        _ => {
            let mut s = String::new();
            std::io::stdin()
                .read_to_string(&mut s)
                .map_err(|e| format!("Cannot read stdin: {e}"))?;
            Ok(s)
        }
    }
}

// ── Matrix parsing ──────────────────────────────────────────────────────────

fn build_from_matrix(
    text: &str,
    alphabet: &Alphabet,
    orientation_flag: Option<&str>,
) -> Result<SequenceLogo, String> {
    let (delim, _) = sniff_delimiter(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        rows.push(t.split(delim).map(|s| s.trim().to_string()).collect());
    }
    if rows.is_empty() {
        return Err("Matrix input has no non-empty rows".to_string());
    }

    let letters = alphabet.letters();
    let orientation = if let Some(k) = orientation_flag {
        match k {
            "rows" => MatrixOrientation::RowsArePositions,
            _ => MatrixOrientation::RowsAreLetters,
        }
    } else {
        // Try autodetect from row/col headers.
        let first_row = &rows[0];
        let first_col: Vec<String> = rows
            .iter()
            .map(|r| r.first().cloned().unwrap_or_default())
            .collect();
        detect_orientation(first_row, &first_col, &letters)
            .unwrap_or_else(|| orientation_from_shape(&rows, letters.len()))
    };

    let matrix = shape_matrix(rows, orientation, &letters)?;
    Ok(SequenceLogo::from_matrix(matrix, alphabet.clone()))
}

fn shape_matrix(
    mut rows: Vec<Vec<String>>,
    orientation: MatrixOrientation,
    letters: &[char],
) -> Result<Vec<Vec<f64>>, String> {
    let perm = if orientation == MatrixOrientation::RowsArePositions {
        if row_is_all_alphabet(&rows[0], letters) {
            let header = rows.remove(0);
            Some(header_permutation(&header, letters)?)
        } else {
            None
        }
    } else if column_is_all_alphabet(&rows, 0, letters) {
        let mut header = Vec::with_capacity(rows.len());
        for r in rows.iter_mut() {
            if !r.is_empty() {
                header.push(r.remove(0));
            }
        }
        Some(header_permutation(&header, letters)?)
    } else {
        None
    };

    if rows.is_empty() {
        return Err("Matrix input has no data rows".to_string());
    }

    match orientation {
        MatrixOrientation::RowsArePositions => {
            let mut matrix = Vec::with_capacity(rows.len());
            for (i, r) in rows.iter().enumerate() {
                let row_f = parse_row_f64(r, i)?;
                if row_f.len() != letters.len() {
                    return Err(format!(
                        "Row {i}: expected {} values (alphabet size), got {}",
                        letters.len(),
                        row_f.len()
                    ));
                }
                if let Some(ref p) = perm {
                    let mut reordered = vec![0.0_f64; letters.len()];
                    for (ci, &v) in row_f.iter().enumerate() {
                        reordered[p[ci]] = v;
                    }
                    matrix.push(reordered);
                } else {
                    matrix.push(row_f);
                }
            }
            Ok(matrix)
        }
        MatrixOrientation::RowsAreLetters => {
            if rows.len() != letters.len() {
                return Err(format!(
                    "JASPAR orientation: expected {} rows (one per letter), got {}",
                    letters.len(),
                    rows.len()
                ));
            }
            let n_positions = rows[0].len();
            if n_positions == 0 {
                return Err("Matrix input has no data columns".to_string());
            }
            let mut matrix = vec![vec![0.0_f64; letters.len()]; n_positions];
            for (li, row) in rows.iter().enumerate() {
                let row_f = parse_row_f64(row, li)?;
                if row_f.len() != n_positions {
                    return Err(format!(
                        "Letter row {li}: expected {n_positions} values, got {}",
                        row_f.len()
                    ));
                }
                let dst = perm.as_ref().map_or(li, |p| p[li]);
                for (pos, v) in row_f.iter().enumerate() {
                    matrix[pos][dst] = *v;
                }
            }
            Ok(matrix)
        }
    }
}

fn header_permutation(header: &[String], letters: &[char]) -> Result<Vec<usize>, String> {
    if header.len() != letters.len() {
        return Err(format!(
            "Matrix header has {} letters, expected {} (alphabet size)",
            header.len(),
            letters.len()
        ));
    }
    let mut seen = vec![false; letters.len()];
    let mut perm = Vec::with_capacity(letters.len());
    for s in header {
        let c = s
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase())
            .ok_or_else(|| "Matrix header contains an empty letter".to_string())?;
        let idx = letters
            .iter()
            .position(|&l| l == c)
            .ok_or_else(|| format!("Matrix header letter '{c}' is not in the alphabet"))?;
        if seen[idx] {
            return Err(format!("Matrix header repeats letter '{c}'"));
        }
        seen[idx] = true;
        perm.push(idx);
    }
    Ok(perm)
}

/// Orientation of a matrix with no letter header row or column: whichever side
/// is as long as the alphabet holds the letters. A square matrix is ambiguous,
/// so it keeps the WebLogo/MEME default and says so.
fn orientation_from_shape(rows: &[Vec<String>], n_letters: usize) -> MatrixOrientation {
    let n_rows = rows.len();
    let n_cols = rows.first().map_or(0, |r| r.len());
    match (n_rows == n_letters, n_cols == n_letters) {
        (true, false) => MatrixOrientation::RowsAreLetters,
        (true, true) => {
            eprintln_safe!(
                "kuva logo: the {n_rows}x{n_cols} matrix has no letter header, so its orientation \
                 is ambiguous; reading rows as positions (pass --orientation cols if rows are letters)"
            );
            MatrixOrientation::RowsArePositions
        }
        _ => MatrixOrientation::RowsArePositions,
    }
}

fn parse_row_f64(row: &[String], row_idx: usize) -> Result<Vec<f64>, String> {
    row.iter()
        .enumerate()
        .map(|(ci, s)| {
            let v = s
                .parse::<f64>()
                .map_err(|_| format!("Row {row_idx} col {ci}: cannot parse '{s}' as a number"))?;
            if !v.is_finite() || v < 0.0 {
                return Err(format!(
                    "Row {row_idx} col {ci}: '{s}' is not a valid count or probability \
                     (values must be finite and non-negative)"
                ));
            }
            Ok(v)
        })
        .collect()
}

fn row_is_all_alphabet(row: &[String], letters: &[char]) -> bool {
    !row.is_empty()
        && row.iter().all(|s| {
            let mut cs = s.chars();
            match (cs.next(), cs.next()) {
                (Some(c), None) => letters.contains(&c.to_ascii_uppercase()),
                _ => false,
            }
        })
}

fn column_is_all_alphabet(rows: &[Vec<String>], col: usize, letters: &[char]) -> bool {
    !rows.is_empty()
        && rows.iter().all(|r| {
            r.get(col)
                .map(|s| {
                    let mut cs = s.chars();
                    matches!(
                        (cs.next(), cs.next()),
                        (Some(c), None) if letters.contains(&c.to_ascii_uppercase())
                    )
                })
                .unwrap_or(false)
        })
}

fn sniff_delimiter(text: &str) -> (char, usize) {
    let mut tab = 0;
    let mut comma = 0;
    for line in text.lines().take(20) {
        tab += line.matches('\t').count();
        comma += line.matches(',').count();
    }
    if tab > comma {
        ('\t', tab)
    } else {
        (',', comma)
    }
}

// ── Enum + preset + color parsing ───────────────────────────────────────────

fn parse_alphabet(s: &str) -> Result<Alphabet, String> {
    match s.to_ascii_lowercase().as_str() {
        "dna" => Ok(Alphabet::Dna),
        "rna" => Ok(Alphabet::Rna),
        "protein" | "aa" | "amino" => Ok(Alphabet::Protein),
        _ => {
            // ASCII letters are uppercased like FASTA input and matrix
            // headers; repeats are dropped (a set keeps this linear).
            let mut seen = std::collections::HashSet::new();
            let letters: Vec<char> = s
                .chars()
                .filter(|c| !c.is_whitespace())
                .map(|c| c.to_ascii_uppercase())
                .filter(|c| seen.insert(*c))
                .collect();
            if letters.is_empty() {
                return Err(format!("Unrecognised alphabet: '{s}'"));
            }
            Ok(Alphabet::Custom(letters))
        }
    }
}

fn parse_units(s: &str) -> LogoUnits {
    match s {
        "probability" => LogoUnits::Probability,
        "frequency" => LogoUnits::Frequency,
        _ => LogoUnits::Bits,
    }
}

/// Logo `--palette` presets in display order (default protein preset first).
/// `parse_preset` and `kuva palettes --logo` both read this table.
pub const LOGO_PRESETS: &[(&str, PalettePreset)] = &[
    ("muted", PalettePreset::Muted),
    ("classic", PalettePreset::Classic),
    ("weblogo", PalettePreset::WebLogo),
    ("shapely", PalettePreset::Shapely),
    ("clustal", PalettePreset::Clustal),
    ("taylor", PalettePreset::Taylor),
    ("mono", PalettePreset::Mono),
];

fn parse_preset(s: &str) -> Result<PalettePreset, String> {
    let lower = s.to_ascii_lowercase();
    LOGO_PRESETS
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|(_, preset)| *preset)
        .ok_or_else(|| {
            let names: Vec<&str> = LOGO_PRESETS.iter().map(|(n, _)| *n).collect();
            format!(
                "Unknown logo palette '{lower}'. Available: {} (run `kuva palettes --logo` to preview)",
                names.join(", ")
            )
        })
}

fn parse_color_overrides(spec: &str) -> Result<Vec<(char, [u8; 3])>, String> {
    let mut out = Vec::new();
    for entry in spec.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (letter, color) = entry
            .split_once('=')
            .ok_or_else(|| format!("--colors entry '{entry}' missing '='; expected 'A=#RRGGBB'"))?;
        let mut cs = letter.trim().chars();
        let c = match (cs.next(), cs.next()) {
            (Some(c), None) => c.to_ascii_uppercase(),
            _ => return Err(format!("--colors: '{letter}' is not a single character")),
        };
        let rgb = parse_hex_color(color.trim())?;
        out.push((c, rgb));
    }
    Ok(out)
}

fn parse_hex_color(s: &str) -> Result<[u8; 3], String> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return Err(format!("expected #RRGGBB, got '{s}'"));
    }
    // `get` rather than indexing: a multi-byte character across an offset is
    // reported as a bad byte instead of panicking.
    let byte = |r: std::ops::Range<usize>| {
        hex.get(r)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .ok_or_else(|| format!("bad hex byte in '{s}'"))
    };
    Ok([byte(0..2)?, byte(2..4)?, byte(4..6)?])
}

fn default_y_label(units: LogoUnits) -> &'static str {
    match units {
        LogoUnits::Probability => "Probability",
        LogoUnits::Frequency => "Count",
        LogoUnits::Bits => "Information (bits)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_alphabet_preserves_uppercase_custom_and_deduplicates() {
        assert_eq!(
            parse_alphabet("MHUL").unwrap().letters(),
            vec!['M', 'H', 'U', 'L']
        );
        assert_eq!(
            parse_alphabet("mhul").unwrap().letters(),
            vec!['M', 'H', 'U', 'L']
        );
        assert_eq!(parse_alphabet("A A B").unwrap().letters(), vec!['A', 'B']);
        assert!(parse_alphabet("   ").is_err());
    }

    #[test]
    fn matrix_header_permutes_columns_into_alphabet_order() {
        let csv = "T,G,C,A\n0.9,0.05,0.03,0.02\n0.1,0.2,0.3,0.4\n";
        let logo = build_from_matrix(csv, &Alphabet::Dna, None).unwrap();
        // Alphabet::Dna canonical order is A, C, G, T.
        assert_eq!(logo.matrix[0], vec![0.02, 0.03, 0.05, 0.9]);
        assert_eq!(logo.matrix[1], vec![0.4, 0.3, 0.2, 0.1]);
    }

    #[test]
    fn jaspar_matrix_header_permutes_rows_into_alphabet_order() {
        let tsv = "T\t0.9\t0.1\nG\t0.05\t0.2\nC\t0.03\t0.3\nA\t0.02\t0.4\n";
        let logo = build_from_matrix(tsv, &Alphabet::Dna, None).unwrap();
        assert_eq!(logo.matrix[0], vec![0.02, 0.03, 0.05, 0.9]);
        assert_eq!(logo.matrix[1], vec![0.4, 0.3, 0.2, 0.1]);
    }

    #[test]
    fn matrix_header_rejects_duplicates_and_empty_body() {
        let dup = "A,A,G,T\n0.25,0.25,0.25,0.25\n";
        assert!(build_from_matrix(dup, &Alphabet::Dna, None).is_err());
        let header_only = "A,C,G,T\n";
        assert!(build_from_matrix(header_only, &Alphabet::Dna, None).is_err());
        let jaspar_header_only = "A\nC\nG\nT\n";
        assert!(build_from_matrix(jaspar_header_only, &Alphabet::Dna, None).is_err());
    }

    #[test]
    fn custom_alphabet_cli_works_for_fasta_and_matrix() {
        let alpha = parse_alphabet("MHUL").unwrap();
        let fasta_logo =
            SequenceLogo::from_fasta_str(">s1\nMHUL\n>s2\nMHUL\n", alpha.clone()).unwrap();
        assert_eq!(fasta_logo.matrix[0], vec![2.0, 0.0, 0.0, 0.0]);
        assert_eq!(fasta_logo.matrix[3], vec![0.0, 0.0, 0.0, 2.0]);

        let pwm = "L,U,H,M\n0.1,0.2,0.3,0.4\n";
        let mat_logo = build_from_matrix(pwm, &alpha, None).unwrap();
        assert_eq!(mat_logo.matrix[0], vec![0.4, 0.3, 0.2, 0.1]);
    }
}
