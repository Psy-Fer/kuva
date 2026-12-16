/// Integration tests for the `kuva` CLI binary.
///
/// Each test spawns the binary as a child process and checks stdout/stderr/exit code.
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

fn kuva_bin() -> Command {
    // Use the debug build produced by `cargo build --bin kuva`.
    let bin = env!("CARGO_BIN_EXE_kuva");
    Command::new(bin)
}

/// Write to a child's stdin, tolerating the child having already exited.
///
/// A test that checks an *error* path races the child: kuva can reject its
/// arguments and exit before the write lands, closing the pipe and producing
/// `BrokenPipe`. That is the binary behaving correctly, not a failure, and the
/// assertions that matter are on the exit status and stderr. Only a genuinely
/// unexpected IO error is worth failing on.
fn write_stdin_tolerating_exit(stdin: &mut std::process::ChildStdin, input: &[u8]) {
    match stdin.write_all(input) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {}
        Err(e) => panic!("write stdin: {e}"),
    }
}

/// Feed `input` to the binary's stdin and return (stdout, stderr, exit_code).
fn run_with_stdin(args: &[&str], input: &str) -> (String, String, i32) {
    let mut cmd = kuva_bin();
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().expect("failed to spawn kuva");
    let mut stdin = child.stdin.take().expect("stdin");
    write_stdin_tolerating_exit(&mut stdin, input.as_bytes());
    drop(stdin);

    let out = child.wait_with_output().expect("wait");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

/// Feed raw `input` bytes to the binary's stdin and return (stdout, stderr, exit_code).
#[cfg(feature = "parquet")]
fn run_with_stdin_bytes(args: &[&str], input: &[u8]) -> (String, String, i32) {
    let mut cmd = kuva_bin();
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().expect("failed to spawn kuva");
    let mut stdin = child.stdin.take().expect("stdin");
    write_stdin_tolerating_exit(&mut stdin, input);
    drop(stdin);

    let out = child.wait_with_output().expect("wait");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

/// Run the binary with a file argument.
fn run_with_file(args: &[&str]) -> (String, String, i32) {
    let out = kuva_bin().args(args).output().expect("failed to run kuva");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

/// Return the absolute path to an example data file.
fn data(filename: &str) -> String {
    format!("{}/examples/data/{}", env!("CARGO_MANIFEST_DIR"), filename)
}

/// Return a test-specific temporary output path and remove stale residue.
fn output_path(filename: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("kuva_test_{}_{}", std::process::id(), filename));
    let _ = fs::remove_file(&path);
    path
}

// ─── tests ────────────────────────────────────────────────────────────────────

/// Piping a TSV scatter through stdin should produce valid SVG on stdout.
#[test]
fn test_scatter_stdout() {
    let tsv = "x\ty\n1\t2\n3\t4\n5\t3\n";
    let (stdout, _stderr, code) = run_with_stdin(
        &[
            "scatter",
            "--title",
            "Scatter Plot",
            "--x-label",
            "X",
            "--y-label",
            "Y",
        ],
        tsv,
    );
    assert_eq!(code, 0, "exit code should be 0");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

/// Writing to a file path should produce a valid SVG file.
#[test]
fn test_bar_to_file() {
    let tsv = "label\tvalue\nApples\t3\nBananas\t5\nCherries\t2\n";
    let tmp = std::env::temp_dir().join("kuva_test_bar.svg");
    let path_str = tmp.to_str().unwrap();

    // Write input to a temp TSV so we can pass it as a positional arg.
    let input_path = std::env::temp_dir().join("kuva_test_bar_input.tsv");
    fs::write(&input_path, tsv).unwrap();

    let (_, stderr, code) = run_with_file(&[
        "bar",
        input_path.to_str().unwrap(),
        "--label-col",
        "label",
        "--value-col",
        "value",
        "--title",
        "Fruit Counts",
        "--x-label",
        "Fruit",
        "--y-label",
        "Count",
        "-o",
        path_str,
    ]);

    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(tmp.exists(), "output file should have been created");
    let content = fs::read_to_string(&tmp).unwrap();
    assert!(content.starts_with("<svg"), "file should contain valid SVG");

    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(&input_path);
}

#[test]
fn test_output_rejects_unsupported_extension_without_creating_file() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let path = output_path("unsupported.txt");
    let path_str = path.to_str().unwrap();

    let (stdout, stderr, code) = run_with_stdin(&["scatter", "-o", path_str], tsv);
    let file_exists = path.exists();
    let _ = fs::remove_file(&path);

    assert_ne!(code, 0, "unsupported output extension should fail");
    assert!(stdout.is_empty(), "failure should not write to stdout");
    assert!(
        stderr.contains(".svg") && stderr.contains(".png") && stderr.contains(".pdf"),
        "error should list supported output extensions; got: {stderr}"
    );
    assert!(!file_exists, "failure should not create an output file");
}

#[test]
fn test_output_rejects_missing_extension_without_creating_file() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let path = output_path("missing_extension");
    let path_str = path.to_str().unwrap();

    let (stdout, stderr, code) = run_with_stdin(&["scatter", "-o", path_str], tsv);
    let file_exists = path.exists();
    let _ = fs::remove_file(&path);

    assert_ne!(code, 0, "extensionless output path should fail");
    assert!(stdout.is_empty(), "failure should not write to stdout");
    assert!(
        stderr.contains(".svg") && stderr.contains(".png") && stderr.contains(".pdf"),
        "error should list supported output extensions; got: {stderr}"
    );
    assert!(!file_exists, "failure should not create an output file");
}

#[test]
fn test_output_validation_precedes_input_reading() {
    let output = output_path("unsupported_before_input.txt");
    let missing_input = output_path("missing_input.tsv");

    let (_, stderr, code) = run_with_file(&[
        "scatter",
        missing_input.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ]);

    assert_ne!(code, 0, "unsupported output extension should fail");
    assert!(
        stderr.contains(".svg") && stderr.contains(".png") && stderr.contains(".pdf"),
        "output validation should fail before reading the missing input; got: {stderr}"
    );
    assert!(!output.exists(), "failure should not create an output file");
}

#[test]
fn test_output_accepts_mixed_case_svg_extension() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let path = output_path("mixed_case.SvG");
    let path_str = path.to_str().unwrap();

    let (_, stderr, code) = run_with_stdin(&["scatter", "-o", path_str], tsv);
    let content = fs::read_to_string(&path);
    let _ = fs::remove_file(&path);

    assert_eq!(code, 0, "mixed-case SVG output failed: {stderr}");
    assert!(
        content.expect("SVG output file").starts_with("<svg"),
        "mixed-case SVG extension should write SVG"
    );
}

#[test]
#[cfg(feature = "png")]
fn test_output_accepts_mixed_case_png_extension() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let path = output_path("mixed_case.PnG");
    let path_str = path.to_str().unwrap();

    let (_, stderr, code) = run_with_stdin(&["scatter", "-o", path_str], tsv);
    let bytes = fs::read(&path);
    let _ = fs::remove_file(&path);

    assert_eq!(code, 0, "mixed-case PNG output failed: {stderr}");
    let image = image::load_from_memory(&bytes.expect("PNG output file"))
        .expect("mixed-case PNG extension should write a decodable PNG");
    assert!(image.width() > 0 && image.height() > 0);
}

#[test]
#[cfg(feature = "pdf")]
fn test_output_accepts_mixed_case_pdf_extension() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let path = output_path("mixed_case.PdF");
    let path_str = path.to_str().unwrap();

    let (_, stderr, code) = run_with_stdin(&["scatter", "-o", path_str], tsv);
    let bytes = fs::read(&path);
    let _ = fs::remove_file(&path);

    assert_eq!(code, 0, "mixed-case PDF output failed: {stderr}");
    let bytes = bytes.expect("PDF output file");
    assert!(
        bytes.starts_with(b"%PDF-") && bytes.len() > 5,
        "mixed-case PDF extension should write a non-empty PDF"
    );
}

/// Histogram with explicit bin count should produce SVG with rect elements (bars).
#[test]
fn test_histogram_bins() {
    let tsv = "1.5\n2.3\n2.7\n3.2\n3.8\n3.9\n4.0\n1.5\n2.1\n3.5\n";
    let (stdout, stderr, code) = run_with_stdin(
        &[
            "histogram",
            "--bins",
            "5",
            "--title",
            "Value Distribution",
            "--x-label",
            "Value",
            "--y-label",
            "Count",
        ],
        tsv,
    );
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<rect"),
        "histogram SVG should contain <rect elements for bars"
    );
}

/// --color-by should produce SVG with two distinct fill colors.
#[test]
fn test_scatter_color_by() {
    let tsv = "x\ty\tgroup\n1\t2\tA\n2\t3\tA\n3\t1\tB\n4\t4\tB\n";
    let (stdout, stderr, code) = run_with_stdin(
        &[
            "scatter",
            "--x",
            "x",
            "--y",
            "y",
            "--color-by",
            "group",
            "--title",
            "Groups",
            "--x-label",
            "X",
            "--y-label",
            "Y",
        ],
        tsv,
    );
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");

    // Extract all fill="#..." values (circle points), filter out backgrounds.
    let fills: Vec<&str> = stdout
        .split("fill=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap_or(""))
        .filter(|s| s.starts_with('#'))
        .collect();

    let unique: std::collections::HashSet<_> = fills.iter().collect();
    assert!(
        unique.len() >= 2,
        "expected at least 2 distinct fill colors for 2 groups; got: {unique:?}"
    );
}

/// Requesting PNG output without the 'png' feature should exit with code 1
/// and print a helpful error containing "--features png".
///
/// Ignored by default: `env!("CARGO_BIN_EXE_kuva")` may point to a stale
/// binary built with `--features png`, causing a false-positive exit 0.
/// Run explicitly after building the binary *without* the png feature:
///   cargo test --test cli_basic test_missing_feature_error -- --ignored
#[test]
#[ignore = "requires binary freshly built without --features png; stale binary causes false-positive"]
#[cfg(not(feature = "png"))]
fn test_missing_feature_error() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let tmp_png = std::env::temp_dir().join("kuva_test_missing.png");

    let (_, stderr, code) = run_with_stdin(&["scatter", "-o", tmp_png.to_str().unwrap()], tsv);
    assert_ne!(code, 0, "should fail when png feature is missing");
    assert!(
        stderr.contains("--features png") || stderr.contains("png"),
        "error message should mention how to enable png; got: {stderr}"
    );

    let _ = fs::remove_file(&tmp_png);
}

// ─── Tier 1: SVG output tests ─────────────────────────────────────────────────

#[test]
#[cfg(feature = "parquet")]
fn test_scatter_parquet_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "scatter",
        &data("scatter.parquet"),
        "--x",
        "x",
        "--y",
        "y",
        "--title",
        "Parquet Scatter",
        "--x-label",
        "X",
        "--y-label",
        "Y",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_line_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "line",
        &data("measurements.tsv"),
        "--x",
        "time",
        "--y",
        "value",
        "--color-by",
        "group",
        "--title",
        "Growth Curves",
        "--x-label",
        "Time",
        "--y-label",
        "Value",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_box_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "box",
        &data("samples.tsv"),
        "--group-col",
        "group",
        "--value-col",
        "expression",
        "--title",
        "Expression by Group",
        "--x-label",
        "Group",
        "--y-label",
        "Expression",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

/// Set A: `--show-mean` adds one mean diamond per group.
#[test]
fn box_show_mean_flag() {
    let run = |extra: &[&str]| {
        let path = data("samples.tsv");
        let mut args = vec![
            "box",
            &path,
            "--group-col",
            "group",
            "--value-col",
            "expression",
        ];
        args.extend_from_slice(extra);
        let (stdout, stderr, code) = run_with_file(&args);
        assert_eq!(code, 0, "{stderr}");
        // Diamonds are the only paths drawn as `M x,y L x,y ...`.
        stdout.matches("<path d=\"M").count() - stdout.matches("<path d=\"M ").count()
    };
    let without = run(&[]);
    let with = run(&["--show-mean"]);
    assert!(with > without, "no mean markers: {with} vs {without}");
    assert_eq!((with - without) % 2, 0, "an edge and a fill per group");
}

/// Set A: `--show-outliers` draws open circles for values beyond the whiskers.
#[test]
fn box_show_outliers_flag() {
    let run = |extra: &[&str]| {
        let path = data("samples.tsv");
        let mut args = vec![
            "box",
            &path,
            "--group-col",
            "group",
            "--value-col",
            "expression",
        ];
        args.extend_from_slice(extra);
        let (stdout, stderr, code) = run_with_file(&args);
        assert_eq!(code, 0, "{stderr}");
        stdout
    };
    let open = |svg: &str| svg.matches("<circle").count();
    let plain = run(&[]);
    let with = run(&["--show-outliers"]);
    assert_eq!(open(&plain), 0, "no circles by default");
    assert!(with.contains("fill=\"none\""), "outlier circles are open");
    assert!(open(&with) > 0, "samples.tsv has outliers");
}

/// Set A: `--var-width` makes boxes of smaller groups narrower.
#[test]
fn box_var_width_flag() {
    // 64 values in group "big", 16 in "small": the small box is half as wide.
    let mut input = String::from("group\tvalue\n");
    for i in 0..64 {
        input.push_str(&format!("big\t{}\n", i % 9));
    }
    for i in 0..16 {
        input.push_str(&format!("small\t{}\n", i % 5));
    }
    let widths = |extra: &[&str]| {
        let mut args = vec![
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--color",
            "#336699",
            "--no-rect-batching",
        ];
        args.extend_from_slice(extra);
        let (stdout, stderr, code) = run_with_stdin(&args, &input);
        assert_eq!(code, 0, "{stderr}");
        stdout
            .split("<rect ")
            .skip(1)
            .map(|r| r.split("/>").next().unwrap_or(""))
            .filter(|r| r.contains("fill=\"#336699\""))
            .filter_map(|r| {
                r.split("width=\"")
                    .nth(1)?
                    .split('"')
                    .next()?
                    .parse::<f64>()
                    .ok()
            })
            .collect::<Vec<f64>>()
    };
    let plain = widths(&[]);
    let var = widths(&["--var-width"]);
    assert!(
        plain.len() > 1 && plain.len() == var.len(),
        "{plain:?} {var:?}"
    );
    let spread = |w: &[f64]| {
        w.iter().cloned().fold(0.0, f64::max) - w.iter().cloned().fold(f64::MAX, f64::min)
    };
    assert!(spread(&plain) < 1e-9, "equal widths by default: {plain:?}");
    assert!(
        (var[1] / var[0] - 0.5).abs() < 0.01,
        "sqrt(16 / 64): {var:?}"
    );
}

/// Set A: `--quantiles` draws a dashed or solid line per quantile; bad entries are refused.
#[test]
fn violin_quantiles_flag() {
    let run = |extra: &[&str]| {
        let path = data("samples.tsv");
        let mut args = vec![
            "violin",
            &path,
            "--group-col",
            "group",
            "--value-col",
            "expression",
        ];
        args.extend_from_slice(extra);
        run_with_file(&args)
    };
    let (plain, _, _) = run(&[]);
    let (with, stderr, code) = run(&["--quantiles", "0.25,0.5,0.75"]);
    assert_eq!(code, 0, "{stderr}");
    // Five groups, two dashed quartile lines each.
    let dashed = |s: &str| s.matches("stroke-dasharray=\"4 2\"").count();
    assert_eq!(dashed(&with) - dashed(&plain), 10);
    for bad in ["1.5", "x", "-0.1"] {
        let (_, stderr, code) = run(&["--quantiles", bad]);
        assert_ne!(code, 0, "{bad} accepted");
        assert!(stderr.contains("quantiles"), "{bad}: {stderr}");
    }
}

#[test]
fn test_violin_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "violin",
        &data("samples.tsv"),
        "--group-col",
        "group",
        "--value-col",
        "expression",
        "--title",
        "Expression Distribution",
        "--x-label",
        "Group",
        "--y-label",
        "Expression",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_pie_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "pie",
        &data("pie.tsv"),
        "--label-col",
        "feature",
        "--value-col",
        "percentage",
        "--title",
        "Genome Composition",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_strip_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "strip",
        &data("samples.tsv"),
        "--group-col",
        "group",
        "--value-col",
        "expression",
        "--title",
        "Expression Spread",
        "--x-label",
        "Group",
        "--y-label",
        "Expression",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_waterfall_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "waterfall",
        &data("waterfall.tsv"),
        "--label-col",
        "process",
        "--value-col",
        "log2fc",
        "--title",
        "Log2 Fold Change",
        "--x-label",
        "Process",
        "--y-label",
        "log2FC",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_stacked_area_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "stacked-area",
        &data("stacked_area.tsv"),
        "--x-col",
        "week",
        "--group-col",
        "species",
        "--y-col",
        "abundance",
        "--title",
        "Species Abundance",
        "--x-label",
        "Week",
        "--y-label",
        "Abundance",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_volcano_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "volcano",
        &data("volcano.tsv"),
        "--name-col",
        "gene",
        "--x-col",
        "log2fc",
        "--y-col",
        "pvalue",
        "--title",
        "Differential Expression",
        "--x-label",
        "log2 Fold Change",
        "--y-label=-log10(p-value)",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_manhattan_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "manhattan",
        &data("gene_stats.tsv"),
        "--chr-col",
        "chr",
        "--pvalue-col",
        "pvalue",
        "--title",
        "GWAS Results",
        "--x-label",
        "Chromosome",
        "--y-label=-log10(p-value)",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_candlestick_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "candlestick",
        &data("candlestick.tsv"),
        "--label-col",
        "date",
        "--open-col",
        "open",
        "--high-col",
        "high",
        "--low-col",
        "low",
        "--close-col",
        "close",
        "--title",
        "Stock Price",
        "--x-label",
        "Date",
        "--y-label",
        "Price (USD)",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_heatmap_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "heatmap",
        &data("heatmap.tsv"),
        "--title",
        "Gene Expression Heatmap",
        "--x-label",
        "Sample",
        "--y-label",
        "Gene",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn heatmap_value_format_flag() {
    let run = |fmt: &str| {
        run_with_file(&[
            "heatmap",
            &data("heatmap.tsv"),
            "--values",
            "--value-format",
            fmt,
        ])
    };
    let (stdout, stderr, code) = run("fixed:3");
    assert_eq!(code, 0, "{stderr}");
    // TP53's first values are -3.38 and 0.5 in the file.
    assert!(stdout.contains(">-3.380</text>") && stdout.contains(">0.500</text>"));
    let (stdout, _, code) = run("int");
    assert_eq!(code, 0);
    assert!(stdout.contains(">-3</text>") && !stdout.contains(">-3.38</text>"));
    let (stdout, _, _) = run("auto");
    assert!(stdout.contains(">-3.38</text>") && stdout.contains(">0.5</text>"));
    for bad in ["fixed:x", "fixed:31", "hex"] {
        let (_, stderr, code) = run(bad);
        assert_ne!(code, 0, "{bad} accepted");
        assert!(stderr.contains("value-format"), "{bad}: {stderr}");
    }
}

/// Set H: `--cell-fraction` sets the share of each cell slot a cell fills.
#[test]
fn heatmap_cell_fraction_flag() {
    // Most common rect width in the output: the cells (the file has 40 of one size).
    let cell_width = |extra: &[&str]| {
        let path = data("heatmap.tsv");
        let mut args = vec!["heatmap", &path, "--no-rect-batching"];
        args.extend_from_slice(extra);
        let (stdout, stderr, code) = run_with_file(&args);
        assert_eq!(code, 0, "{stderr}");
        let mut counts: Vec<(String, usize)> = Vec::new();
        for w in stdout.split(" width=\"").skip(1) {
            let w = w.split('"').next().unwrap().to_string();
            match counts.iter_mut().find(|(k, _)| *k == w) {
                Some(c) => c.1 += 1,
                None => counts.push((w, 1)),
            }
        }
        counts.sort_by_key(|c| std::cmp::Reverse(c.1));
        counts[0].0.parse::<f64>().unwrap()
    };
    let default = cell_width(&[]);
    let half = cell_width(&["--cell-fraction", "0.5"]);
    assert!(
        (half / default - 0.5 / 0.99).abs() < 0.01,
        "0.5 should draw cells about half the default width: {half} vs {default}"
    );
    for bad in ["0.4", "1.5", "x", "NaN"] {
        let (_, stderr, code) =
            run_with_file(&["heatmap", &data("heatmap.tsv"), "--cell-fraction", bad]);
        assert_ne!(code, 0, "{bad} accepted");
        assert!(stderr.contains("cell-fraction"), "{bad}: {stderr}");
    }
}

#[test]
fn test_hist2d_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "hist2d",
        &data("hist2d.tsv"),
        "--x",
        "x",
        "--y",
        "y",
        "--title",
        "2D Density",
        "--x-label",
        "X",
        "--y-label",
        "Y",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_contour_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "contour",
        &data("contour.tsv"),
        "--x",
        "x",
        "--y",
        "y",
        "--z",
        "density",
        "--title",
        "Density Contour",
        "--x-label",
        "X",
        "--y-label",
        "Y",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_dot_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "dot",
        &data("dot.tsv"),
        "--x-col",
        "pathway",
        "--y-col",
        "cell_type",
        "--size-col",
        "pct_expressed",
        "--color-col",
        "mean_expr",
        "--title",
        "Gene Expression by Cell Type",
        "--x-label",
        "Pathway",
        "--y-label",
        "Cell Type",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_upset_svg() {
    let (stdout, stderr, code) =
        run_with_file(&["upset", &data("upset.tsv"), "--title", "Set Intersections"]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_chord_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "chord",
        &data("chord.tsv"),
        "--title",
        "Cell Type Co-occurrence",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_sankey_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "sankey",
        &data("sankey.tsv"),
        "--source-col",
        "source",
        "--target-col",
        "target",
        "--value-col",
        "value",
        "--title",
        "Flow Diagram",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_sankey_alluvium_svg() {
    let tsv = "\
tissue\tcluster\tsex\tcount
B CELL\t4\tmale\t9
BRAIN\t1\tfemale\t1
BRAIN\t1\tmale\t1
HEART\t3\tmale\t3
STOMACH\t2\tfemale\t3
";
    let (stdout, stderr, code) = run_with_stdin(
        &[
            "sankey",
            "--axis-col",
            "tissue",
            "--axis-col",
            "cluster",
            "--axis-col",
            "sex",
            "--value-col",
            "count",
            "--node-order",
            "crossings",
            "--node-order-seed",
            "42",
            "--coloring",
            "left",
            "--title",
            "Alluvium",
        ],
        tsv,
    );
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_phylo_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "phylo",
        &data("phylo.tsv"),
        "--parent-col",
        "parent",
        "--child-col",
        "child",
        "--length-col",
        "length",
        "--title",
        "Phylogenetic Tree",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_synteny_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "synteny",
        &data("synteny_seqs.tsv"),
        "--blocks-file",
        &data("synteny_blocks.tsv"),
        "--title",
        "Synteny Map",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_network_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "network",
        &data("network.tsv"),
        "--source-col",
        "source",
        "--target-col",
        "target",
        "--title",
        "Gene Regulatory Network",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_network_has_circles() {
    let (stdout, _stderr, code) = run_with_file(&[
        "network",
        &data("network.tsv"),
        "--source-col",
        "source",
        "--target-col",
        "target",
        "--labels",
    ]);
    assert_eq!(code, 0);
    assert!(
        stdout.contains("<circle"),
        "network SVG should contain <circle elements for nodes"
    );
    assert!(
        stdout.contains("<text"),
        "network SVG with --labels should contain <text elements"
    );
}

#[test]
fn test_network_matrix_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "network",
        &data("network_matrix.tsv"),
        "--matrix",
        "--directed",
        "--labels",
        "--title",
        "Matrix Network",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
    assert!(
        stdout.contains("<circle"),
        "matrix network should have nodes"
    );
}

#[test]
fn test_network_kk_layout() {
    let (stdout, stderr, code) = run_with_file(&[
        "network",
        &data("network.tsv"),
        "--source-col",
        "source",
        "--target-col",
        "target",
        "--layout",
        "kk",
        "--labels",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_network_directed_weighted() {
    let (stdout, stderr, code) = run_with_file(&[
        "network",
        &data("network.tsv"),
        "--source-col",
        "source",
        "--target-col",
        "target",
        "--weight-col",
        "weight",
        "--directed",
        "--labels",
        "--group-col",
        "group",
        "--legend",
        "pathway",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<path"),
        "directed network should have arrowhead paths"
    );
}

#[test]
fn test_network_bad_layout_errors() {
    let (_stdout, stderr, code) = run_with_file(&[
        "network",
        &data("network.tsv"),
        "--source-col",
        "source",
        "--target-col",
        "target",
        "--layout",
        "bogus",
    ]);
    assert_ne!(code, 0, "bad layout should fail");
    assert!(
        stderr.contains("unknown layout"),
        "error should mention unknown layout"
    );
}

// ─── Tier 2: Content verification tests ──────────────────────────────────────

#[test]
fn test_scatter_has_circles() {
    let tsv = "x\ty\n1\t2\n3\t4\n5\t3\n";
    let (stdout, _stderr, code) = run_with_stdin(
        &[
            "scatter",
            "--title",
            "Scatter",
            "--x-label",
            "X",
            "--y-label",
            "Y",
        ],
        tsv,
    );
    assert_eq!(code, 0);
    assert!(
        stdout.contains("<circle"),
        "scatter SVG should contain <circle elements"
    );
}

#[test]
#[cfg(feature = "parquet")]
fn test_scatter_parquet_color_by_has_multiple_colors() {
    let (stdout, stderr, code) = run_with_file(&[
        "scatter",
        &data("scatter.parquet"),
        "--x",
        "x",
        "--y",
        "y",
        "--color-by",
        "group",
        "--title",
        "Parquet Groups",
        "--x-label",
        "X",
        "--y-label",
        "Y",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");

    let fills: Vec<&str> = stdout
        .split("fill=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap_or(""))
        .filter(|s| s.starts_with('#'))
        .collect();

    let unique: std::collections::HashSet<_> = fills.iter().collect();
    assert!(
        unique.len() >= 2,
        "expected at least 2 distinct fill colors for parquet groups; got: {unique:?}"
    );
}

#[test]
#[cfg(feature = "parquet")]
fn test_scatter_parquet_multi_y_legend_labels() {
    let (stdout, stderr, code) = run_with_file(&[
        "scatter",
        &data("scatter.parquet"),
        "--y",
        "x,y",
        "--legend",
        "--interactive",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains(r#"data-group="x""#),
        "expected parquet multi-y SVG to contain data-group=\"x\"; stdout: {stdout}"
    );
    assert!(
        stdout.contains(r#"data-group="y""#),
        "expected parquet multi-y SVG to contain data-group=\"y\"; stdout: {stdout}"
    );
}

#[test]
fn test_line_has_path() {
    let (stdout, stderr, code) = run_with_file(&[
        "line",
        &data("measurements.tsv"),
        "--x",
        "time",
        "--y",
        "value",
        "--color-by",
        "group",
        "--title",
        "Growth Curves",
        "--x-label",
        "Time",
        "--y-label",
        "Value",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<path"),
        "line SVG should contain <path elements"
    );
}

#[test]
fn test_bar_has_rects_and_labels() {
    let (stdout, stderr, code) = run_with_file(&[
        "bar",
        &data("bar.tsv"),
        "--label-col",
        "category",
        "--value-col",
        "count",
        "--title",
        "Category Counts",
        "--x-label",
        "Category",
        "--y-label",
        "Count",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<rect"),
        "bar SVG should contain <rect elements"
    );
    assert!(
        stdout.contains("DNA repair"),
        "bar SVG should contain category label 'DNA repair'"
    );
}

#[test]
fn test_sankey_alluvium_cli_content() {
    let tsv = "\
tissue\tcluster\tsex\tcount
Wildlings\tCamp\tWildlings\t10
North\tCastle\tNorth\t8
Wildlings\tCastle\tNorth\t3
North\tCamp\tWildlings\t2
";
    let (stdout, stderr, code) = run_with_stdin(
        &[
            "sankey",
            "--axis-col",
            "tissue",
            "--axis-col",
            "cluster",
            "--axis-col",
            "sex",
            "--value-col",
            "count",
            "--node-order",
            "crossings",
            "--coloring",
            "left",
            "--title",
            "Alluvium",
        ],
        tsv,
    );
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<path"),
        "alluvium SVG should contain ribbon paths"
    );
    assert!(
        stdout.contains("Wildlings") && stdout.contains("Castle"),
        "alluvium SVG should contain axis labels and node labels"
    );
}

#[test]
fn test_heatmap_has_grid_cells() {
    let (stdout, stderr, code) = run_with_file(&[
        "heatmap",
        &data("heatmap.tsv"),
        "--title",
        "Expression Heatmap",
        "--x-label",
        "Sample",
        "--y-label",
        "Gene",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    let rect_count = stdout.matches("<rect").count();
    assert!(
        rect_count >= 30,
        "heatmap SVG should have at least 30 <rect elements; got {rect_count}"
    );
}

#[test]
fn test_volcano_threshold_line() {
    let (stdout, stderr, code) = run_with_file(&[
        "volcano",
        &data("volcano.tsv"),
        "--name-col",
        "gene",
        "--x-col",
        "log2fc",
        "--y-col",
        "pvalue",
        "--title",
        "Differential Expression",
        "--x-label",
        "log2 Fold Change",
        "--y-label=-log10(p-value)",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("stroke-dasharray"),
        "volcano SVG should contain dashed threshold lines"
    );
}

#[test]
fn test_manhattan_chromosome_labels() {
    let (stdout, stderr, code) = run_with_file(&[
        "manhattan",
        &data("gene_stats.tsv"),
        "--chr-col",
        "chr",
        "--pvalue-col",
        "pvalue",
        "--title",
        "GWAS Results",
        "--x-label",
        "Chromosome",
        "--y-label=-log10(p-value)",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("chr1"),
        "manhattan SVG should contain chromosome label text 'chr1'"
    );
}

#[test]
fn test_pie_has_paths_and_legend() {
    let (stdout, stderr, code) = run_with_file(&[
        "pie",
        &data("pie.tsv"),
        "--label-col",
        "feature",
        "--value-col",
        "percentage",
        "--legend",
        "--title",
        "Genome Composition",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<path"),
        "pie SVG should contain <path elements"
    );
    assert!(
        stdout.contains("Intron"),
        "pie SVG should contain legend entry 'Intron'"
    );
}

// ─── Tier 3: Terminal output tests ───────────────────────────────────────────
//
// All tests pass --term-width and --term-height explicitly so the running
// terminal's dimensions never influence the output.

fn is_terminal_output(s: &str) -> bool {
    // Terminal output contains ANSI escape sequences; it must NOT look like SVG.
    !s.trim_start().starts_with("<svg") && !s.is_empty()
}

#[test]
fn test_scatter_terminal() {
    let tsv = "x\ty\n1\t2\n3\t4\n5\t3\n2\t5\n4\t1\n";
    let (stdout, stderr, code) = run_with_stdin(
        &[
            "scatter",
            "--terminal",
            "--term-width",
            "80",
            "--term-height",
            "24",
            "--x-label",
            "X",
            "--y-label",
            "Y",
        ],
        tsv,
    );
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
    assert!(
        stdout
            .chars()
            .any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)),
        "scatter terminal output should contain braille dots"
    );
}

#[test]
fn test_bar_terminal() {
    let tsv = "label\tvalue\nA\t10\nB\t20\nC\t15\n";
    let (stdout, stderr, code) = run_with_stdin(
        &[
            "bar",
            "--label-col",
            "label",
            "--value-col",
            "value",
            "--terminal",
            "--term-width",
            "80",
            "--term-height",
            "24",
        ],
        tsv,
    );
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
    assert!(
        stdout.contains('█'),
        "bar terminal output should contain block characters"
    );
}

#[test]
fn test_histogram_terminal() {
    let tsv = "1.5\n2.3\n2.7\n3.2\n3.8\n3.9\n4.0\n1.5\n2.1\n3.5\n";
    let (stdout, stderr, code) = run_with_stdin(
        &[
            "histogram",
            "--bins",
            "5",
            "--terminal",
            "--term-width",
            "80",
            "--term-height",
            "24",
        ],
        tsv,
    );
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
    assert!(
        stdout.contains('█'),
        "histogram terminal output should contain block characters"
    );
}

#[test]
fn test_line_terminal() {
    let (stdout, stderr, code) = run_with_file(&[
        "line",
        &data("measurements.tsv"),
        "--x",
        "time",
        "--y",
        "value",
        "--color-by",
        "group",
        "--terminal",
        "--term-width",
        "80",
        "--term-height",
        "24",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
}

#[test]
fn test_pie_terminal() {
    let (stdout, stderr, code) = run_with_file(&[
        "pie",
        &data("pie.tsv"),
        "--label-col",
        "feature",
        "--value-col",
        "percentage",
        "--terminal",
        "--term-width",
        "80",
        "--term-height",
        "24",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
    assert!(
        stdout
            .chars()
            .any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)),
        "pie terminal output should contain braille arcs"
    );
}

#[test]
fn test_box_terminal() {
    let (stdout, stderr, code) = run_with_file(&[
        "box",
        &data("samples.tsv"),
        "--group-col",
        "group",
        "--value-col",
        "expression",
        "--terminal",
        "--term-width",
        "80",
        "--term-height",
        "24",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
}

#[test]
fn test_violin_terminal() {
    let (stdout, stderr, code) = run_with_file(&[
        "violin",
        &data("samples.tsv"),
        "--group-col",
        "group",
        "--value-col",
        "expression",
        "--terminal",
        "--term-width",
        "80",
        "--term-height",
        "24",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
}

#[test]
fn test_volcano_terminal() {
    let (stdout, stderr, code) = run_with_file(&[
        "volcano",
        &data("volcano.tsv"),
        "--name-col",
        "gene",
        "--x-col",
        "log2fc",
        "--y-col",
        "pvalue",
        "--terminal",
        "--term-width",
        "80",
        "--term-height",
        "24",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
}

#[test]
fn test_heatmap_terminal() {
    let (stdout, stderr, code) = run_with_file(&[
        "heatmap",
        &data("heatmap.tsv"),
        "--terminal",
        "--term-width",
        "80",
        "--term-height",
        "24",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
    assert!(
        stdout.contains('█'),
        "heatmap terminal output should contain block characters"
    );
}

#[test]
fn test_strip_terminal() {
    let (stdout, stderr, code) = run_with_file(&[
        "strip",
        &data("samples.tsv"),
        "--group-col",
        "group",
        "--value-col",
        "expression",
        "--terminal",
        "--term-width",
        "80",
        "--term-height",
        "24",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        is_terminal_output(&stdout),
        "expected terminal output, not SVG"
    );
}

// ─── Tier 4: Error-path tests ─────────────────────────────────────────────────

#[test]
fn test_bad_column_name() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let (_, stderr, code) = run_with_stdin(&["scatter", "--x", "nonexistent_col"], tsv);
    assert_ne!(code, 0, "should fail when column name does not exist");
    assert!(
        stderr.contains("nonexistent_col"),
        "error message should mention the bad column name; got: {stderr}"
    );
}

#[test]
#[cfg(feature = "parquet")]
fn test_scatter_parquet_stdin_bad_column_name_reports_parquet_error() {
    let parquet = fs::read(data("scatter.parquet")).expect("read scatter.parquet");
    let (_, stderr, code) =
        run_with_stdin_bytes(&["scatter", "--x", "x", "--y", "does_not_exist"], &parquet);
    assert_ne!(
        code, 0,
        "should fail when parquet column name does not exist"
    );
    assert!(
        stderr.contains("does_not_exist"),
        "error message should mention the bad parquet column name; got: {stderr}"
    );
    assert!(
        !stderr.contains("Could not read stdin as a valid string"),
        "stderr should report the parquet error, not a UTF-8 fallback error; got: {stderr}"
    );
}

#[test]
fn test_empty_stdin() {
    let (_, stderr, code) = run_with_stdin(&["scatter"], "");
    assert_ne!(code, 0, "should fail on empty input");
    assert!(
        !stderr.is_empty(),
        "stderr should be non-empty on empty input"
    );
}

/// Ignored by default: same stale-binary caveat as `test_missing_feature_error`.
/// Run explicitly after building without --features pdf:
///   cargo test --test cli_basic test_missing_feature_pdf -- --ignored
#[test]
#[ignore = "requires binary freshly built without --features pdf; stale binary causes false-positive"]
#[cfg(not(feature = "pdf"))]
fn test_missing_feature_pdf() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let tmp_pdf = std::env::temp_dir().join("kuva_test_missing.pdf");

    let (_, stderr, code) = run_with_stdin(&["scatter", "-o", tmp_pdf.to_str().unwrap()], tsv);
    assert_ne!(code, 0, "should fail when pdf feature is missing");
    assert!(
        stderr.contains("pdf"),
        "error message should mention pdf; got: {stderr}"
    );

    let _ = fs::remove_file(&tmp_pdf);
}

// ── forest ───────────────────────────────────────────────────────────────────

#[test]
fn test_forest_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "forest",
        &data("forest.tsv"),
        "--label-col",
        "study",
        "--estimate-col",
        "estimate",
        "--ci-lower-col",
        "ci_lower",
        "--ci-upper-col",
        "ci_upper",
        "--title",
        "Meta-Analysis",
        "--x-label",
        "Effect Size",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_forest_has_lines_and_circles() {
    let (stdout, stderr, code) = run_with_file(&[
        "forest",
        &data("forest.tsv"),
        "--label-col",
        "study",
        "--estimate-col",
        "estimate",
        "--ci-lower-col",
        "ci_lower",
        "--ci-upper-col",
        "ci_upper",
        "--weight-col",
        "weight",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<line"),
        "SVG should contain line elements (CI whiskers)"
    );
    assert!(
        stdout.contains("<rect"),
        "SVG should contain rect elements (point estimates)"
    );
    assert!(
        stdout.contains("stroke-dasharray"),
        "SVG should contain dashed null line"
    );
}

// ── scatter3d ────────────────────────────────────────────────────────────────

#[test]
fn test_scatter3d_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "scatter3d",
        &data("scatter3d.tsv"),
        "--x",
        "x",
        "--y",
        "y",
        "--z",
        "z",
        "--title",
        "3D Scatter",
        "--x-label",
        "X",
        "--y-label",
        "Y",
        "--z-label",
        "Z",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

#[test]
fn test_scatter3d_has_circles_and_lines() {
    let (stdout, stderr, code) = run_with_file(&[
        "scatter3d",
        &data("scatter3d.tsv"),
        "--x",
        "x",
        "--y",
        "y",
        "--z",
        "z",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<circle"),
        "SVG should contain circle markers"
    );
    assert!(
        stdout.contains("<line"),
        "SVG should contain line elements (box edges)"
    );
}

#[test]
fn test_scatter3d_color_by() {
    let (stdout, stderr, code) = run_with_file(&[
        "scatter3d",
        &data("scatter3d.tsv"),
        "--x",
        "x",
        "--y",
        "y",
        "--z",
        "z",
        "--color-by",
        "group",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
    assert!(
        stdout.contains("<circle"),
        "SVG should contain circle markers"
    );
}

/// `--color-by` used to size the legend box with a char-count proxy plus a hard
/// 80px floor, leaving dead space beside short group labels ("A"/"B"/"C").
/// Regression: the box must now hug the real measured label width.
#[test]
fn test_scatter3d_color_by_legend_box_hugs_short_labels() {
    let (stdout, stderr, code) = run_with_file(&[
        "scatter3d",
        &data("scatter3d.tsv"),
        "--x",
        "x",
        "--y",
        "y",
        "--z",
        "z",
        "--color-by",
        "group",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");

    // The legend background rect is filled with the theme's legend_bg color
    // (resolved to "#ffffff"), distinct from the canvas background's literal
    // "white" fill, so it's the only rect matching this needle.
    let needle = "fill=\"#ffffff\"";
    let start = stdout.find(needle).expect("legend background rect present");
    let tag_start = stdout[..start].rfind("<rect").expect("opening <rect");
    let tag = &stdout[tag_start..start];
    let key = "width=\"";
    let s = tag.find(key).expect("width attr") + key.len();
    let e = tag[s..].find('"').unwrap() + s;
    let width: f64 = tag[s..e].parse().unwrap();

    assert!(
        width < 70.0,
        "legend box width {width} should hug short group labels (A/B/C), \
         not the old fixed 80px floor"
    );
}

// ── ragged matrices ──────────────────────────────────────────────────────────

/// Matrix input whose rows (or header) have different field counts is an
/// error, not a panic or a misaligned matrix.
#[test]
fn test_ragged_matrix_input_is_an_error() {
    let cases: [(&[&str], &str, &str); 4] = [
        (
            &["heatmap"],
            "row\ta\tb\tc\nr1\t1\t2\t3\nr2\t4\t5\t6\t7\n",
            "data row 2 has 5 fields but the first data row has 4",
        ),
        (
            &["heatmap"],
            "row\ta\tb\tc\nr1\t1\t2\t3\nr2\t4\n",
            "data row 2 has 2 fields but the first data row has 4",
        ),
        (
            &["heatmap"],
            "row\ta\tb\tc\td\nr1\t1\t2\t3\nr2\t4\t5\t6\n",
            "the header has 5 fields but the first data row has 4",
        ),
        (
            &["surface3d", "--matrix", "--no-header"],
            "1\t2\t3\n4\t5\n6\t7\t8\n",
            "data row 2 has 2 fields but the first data row has 3",
        ),
    ];
    for (args, input, msg) in cases {
        let (_, stderr, code) = run_with_stdin(args, input);
        assert_eq!(code, 1, "{args:?}: {stderr}");
        assert!(stderr.contains(msg), "{args:?}: {stderr}");
    }
}

// ── surface3d ────────────────────────────────────────────────────────────────

#[test]
fn test_surface3d_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "surface3d",
        &data("surface3d.tsv"),
        "--x",
        "x",
        "--y",
        "y",
        "--z",
        "z",
        "--z-color",
        "viridis",
        "--title",
        "3D Surface",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
}

/// A NaN or infinite x or y would add a grid column or row of its own per row
/// (NaN never dedups) and put its z in the first column. `col_f64` refuses
/// non-finite values, so the CLI stops with an error instead.
#[test]
fn test_surface3d_refuses_non_finite_coordinates() {
    let args = ["surface3d", "--x", "x", "--y", "y", "--z", "z"];
    for bad in ["NaN\t0", "0\tinf", "-inf\t1"] {
        let input = format!("x\ty\tz\n0\t0\t1\n1\t1\t2\n{bad}\t9\n");
        let (stdout, stderr, code) = run_with_stdin(&args, &input);
        assert_ne!(code, 0, "{bad}: should fail");
        assert!(stdout.is_empty(), "{bad}: no SVG expected");
        assert!(stderr.contains("is not finite"), "{bad}: stderr: {stderr}");
    }
}

#[test]
fn test_surface3d_has_paths() {
    let (stdout, stderr, code) = run_with_file(&[
        "surface3d",
        &data("surface3d.tsv"),
        "--x",
        "x",
        "--y",
        "y",
        "--z",
        "z",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("<path"),
        "SVG should contain path elements (surface faces)"
    );
}

// ── colormap string parsing via CLI ──────────────────────────────────────────

/// Diverging colormap names should be accepted by `kuva heatmap --colormap` and
/// produce valid SVG.  Tests each diverging name plus representative aliases.
#[test]
fn test_heatmap_colormap_diverging_names() {
    // Each entry: (--colormap value, description)
    let cases: &[&str] = &[
        "brown-green",
        "browngreen",
        "brbg",
        "pink-green",
        "pinkgreen",
        "piyg",
        "purple-green",
        "purplegreen",
        "prgn",
        "purple-orange",
        "purpleorange",
        "puor",
        "red-blue",
        "redblue",
        "rdbu",
        "red-grey",
        "redgrey",
        "rdgy",
        "red-yellow-blue",
        "rdylbu",
        "red-yellow-green",
        "rdylgn",
        "spectral",
    ];

    // Long-format TSV: (row, col, value) triples; use --long-format
    let tsv =
        "row\tcol\tvalue\nA\tX\t-3.0\nA\tY\t0.0\nA\tZ\t3.0\nB\tX\t-1.0\nB\tY\t0.0\nB\tZ\t1.0\n";

    for name in cases {
        let (stdout, stderr, code) =
            run_with_stdin(&["heatmap", "--long-format", "--colormap", name], tsv);
        assert_eq!(code, 0, "--colormap {name} should exit 0; stderr: {stderr}");
        assert!(
            stdout.starts_with("<svg"),
            "--colormap {name} output should start with <svg"
        );
        // No unknown-colormap warning should appear for recognized names
        assert!(
            !stderr.contains("unknown colormap"),
            "--colormap {name} emitted unknown colormap warning: {stderr}"
        );
    }
}

/// `parse_colormap` aliases: hyphens, no-separator, and d3 abbreviations
/// should all resolve without an "unknown colormap" warning on stderr.
#[test]
fn test_heatmap_colormap_sequential_aliases() {
    let tsv = "row\tcol\tval\nA\tX\t5\nA\tY\t10\nB\tX\t15\nB\tY\t20\n";
    let aliases: &[&str] = &[
        "viridis",
        "inferno",
        "magma",
        "plasma",
        "cividis",
        "turbo",
        "warm",
        "cool",
        "cubehelix",
        "blues",
        "greens",
        "grayscale",
        "grey",
        "gray",
        "oranges",
        "purples",
        "reds",
        "blue-green",
        "bugn",
        "orange-red",
        "orrd",
        "yellow-green",
        "ylgn",
        "yellow-orange-red",
        "ylorrd",
        "rainbow",
        "sinebow",
    ];

    for name in aliases {
        let (_, stderr, code) =
            run_with_stdin(&["heatmap", "--long-format", "--colormap", name], tsv);
        assert_eq!(code, 0, "--colormap {name} exit code; stderr: {stderr}");
        assert!(
            !stderr.contains("unknown colormap"),
            "--colormap {name} should not warn 'unknown colormap'; stderr: {stderr}"
        );
    }
}

/// An unrecognized colormap name should warn on stderr but still exit 0 and
/// produce SVG (falls back to Viridis).
#[test]
fn test_heatmap_colormap_unknown_warns_but_succeeds() {
    let tsv = "x\ty\tv\n1\t1\t5\n1\t2\t10\n";
    let (stdout, stderr, code) = run_with_stdin(
        &["heatmap", "--long-format", "--colormap", "notacolormap"],
        tsv,
    );
    assert_eq!(code, 0, "unknown colormap should still exit 0");
    assert!(stdout.starts_with("<svg"), "should still produce SVG");
    assert!(
        stderr.contains("unknown colormap"),
        "should warn about unknown colormap; stderr: {stderr}"
    );
}

// ── quiver ───────────────────────────────────────────────────────────────────

#[test]
fn test_quiver_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "quiver",
        &data("quiver.tsv"),
        "--auto-scale",
        "0.8",
        "--title",
        "Vector Field",
        "--x-label",
        "x",
        "--y-label",
        "y",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
    // Arrow = line (shaft) + path (head). Every arrow adds at least one of each.
    assert!(
        stdout.matches("<path").count() >= 60,
        "expected arrow-head paths; got {}",
        stdout.matches("<path").count()
    );
}

#[test]
fn test_quiver_colormap_adds_colorbar() {
    let plain = run_with_file(&["quiver", &data("quiver.tsv"), "--auto-scale", "0.8"]).0;
    let with_cmap = run_with_file(&[
        "quiver",
        &data("quiver.tsv"),
        "--auto-scale",
        "0.8",
        "--colormap",
        "viridis",
        "--colorbar-label",
        "Speed",
    ])
    .0;
    assert!(plain.starts_with("<svg") && with_cmap.starts_with("<svg"));
    // Colorbar widens the canvas and adds the label text to the SVG.
    assert!(
        with_cmap.contains("Speed"),
        "colorbar label should appear in SVG"
    );
    let plain_w = extract_width(&plain);
    let cmap_w = extract_width(&with_cmap);
    assert!(
        cmap_w > plain_w,
        "colormap version should be wider ({cmap_w} vs {plain_w})"
    );
}

fn extract_width(svg: &str) -> f64 {
    let start = svg.find("width=\"").expect("width attr") + 7;
    let end = svg[start..].find('"').expect("close quote");
    svg[start..start + end].parse().expect("parse width")
}

#[test]
fn test_quiver_cli_pivot_middle() {
    // --pivot middle must be accepted and produce a shifted-endpoint SVG
    // that differs from the tail-default output.
    let default_out = run_with_file(&["quiver", &data("quiver.tsv"), "--no-grid"]).0;
    let middle_out = run_with_file(&[
        "quiver",
        &data("quiver.tsv"),
        "--no-grid",
        "--pivot",
        "middle",
    ])
    .0;
    assert!(default_out.starts_with("<svg"));
    assert!(middle_out.starts_with("<svg"));
    assert_ne!(
        default_out, middle_out,
        "--pivot middle should produce a different SVG than the tail default"
    );
}

#[test]
fn test_quiver_cli_tight_bounds_emits_clip_path() {
    let (stdout, _, code) =
        run_with_file(&["quiver", &data("quiver.tsv"), "--no-grid", "--tight-bounds"]);
    assert_eq!(code, 0);
    assert!(
        stdout.contains("clipPath") || stdout.contains("clip-path"),
        "--tight-bounds should emit a clip-path"
    );
}

#[test]
fn test_quiver_cli_no_clip_suppresses_clip_with_tight_bounds() {
    let (stdout, _, code) = run_with_file(&[
        "quiver",
        &data("quiver.tsv"),
        "--no-grid",
        "--tight-bounds",
        "--no-clip",
    ]);
    assert_eq!(code, 0);
    assert!(
        !stdout.contains("kuva-quiver-clip"),
        "--no-clip must suppress the quiver clip-path even with --tight-bounds"
    );
}

#[test]
fn test_quiver_cli_colorbar_label() {
    let (stdout, stderr, code) = run_with_file(&[
        "quiver",
        &data("quiver.tsv"),
        "--no-grid",
        "--colormap",
        "viridis",
        "--colorbar-label",
        "Speed",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("Speed"),
        "--colorbar-label text should appear in SVG"
    );
}

#[test]
fn test_quiver_cli_legend() {
    let (stdout, stderr, code) = run_with_file(&[
        "quiver",
        &data("quiver.tsv"),
        "--no-grid",
        "--legend",
        "wind",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("wind"),
        "--legend text should appear in SVG"
    );
}

#[test]
fn test_quiver_cli_head_length_accepted() {
    // Explicit head dims should be accepted without the mutex-with-proportional
    // fallback blowing up. Compare output to default to confirm the flag did
    // something.
    let default_out = run_with_file(&["quiver", &data("quiver.tsv"), "--no-grid"]).0;
    let big_head_out = run_with_file(&[
        "quiver",
        &data("quiver.tsv"),
        "--no-grid",
        "--head-length",
        "20",
        "--head-width",
        "8",
    ])
    .0;
    assert!(default_out.starts_with("<svg"));
    assert!(big_head_out.starts_with("<svg"));
    assert_ne!(
        default_out.len(),
        big_head_out.len(),
        "--head-length/--head-width should change SVG byte length vs defaults"
    );
}

#[test]
fn test_quiver_scale_auto_scale_exclusive() {
    let (_, stderr, code) = run_with_file(&[
        "quiver",
        &data("quiver.tsv"),
        "--arrow-scale",
        "1.0",
        "--auto-scale",
        "0.8",
    ]);
    assert_ne!(code, 0, "mutually exclusive flags should error");
    assert!(
        stderr.to_ascii_lowercase().contains("cannot be used with")
            || stderr.to_ascii_lowercase().contains("conflict"),
        "expected conflict error; got: {stderr}"
    );
}

// ── pareto ───────────────────────────────────────────────────────────────────

#[test]
fn test_pareto_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "pareto",
        &data("pareto.tsv"),
        "--label-col",
        "category",
        "--value-col",
        "count",
        "--title",
        "Error Categories",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
    assert!(stdout.contains("<rect"), "should contain bars");
    assert!(
        stdout.contains("Missing field"),
        "should contain a category label"
    );
}

#[test]
fn test_pareto_styled_options() {
    let (stdout, stderr, code) = run_with_file(&[
        "pareto",
        &data("pareto.tsv"),
        "--label-col",
        "category",
        "--value-col",
        "count",
        "--color",
        "seagreen",
        "--line-color",
        "darkorange",
        "--threshold",
        "90",
        "--cumulative-labels",
        "--legend",
        "Count,Cumulative %",
        "--title",
        "Pareto Styled",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.contains("Count"), "should contain bar legend label");
    assert!(
        stdout.contains("Cumulative %"),
        "should contain line legend label"
    );
}

/// Values that sum to zero or less render the bars without a cumulative line.
#[test]
fn test_pareto_zero_or_negative_total() {
    for tsv in [
        "cat\tcount\na\t0\nb\t0\nc\t0\n",
        "cat\tcount\na\t4\nb\t-4\n",
        "cat\tcount\na\t1\nb\t-6\n",
    ] {
        let (stdout, stderr, code) = run_with_stdin(&["pareto", "--cumulative-labels"], tsv);
        assert_eq!(code, 0, "{tsv:?}: {stderr}");
        assert!(stdout.starts_with("<svg"));
        assert!(!stdout.contains("<polyline"), "{tsv:?}");
    }
}

#[test]
fn test_pareto_horizontal_and_max_categories() {
    let (stdout, stderr, code) = run_with_file(&[
        "pareto",
        &data("pareto.tsv"),
        "--label-col",
        "category",
        "--value-col",
        "count",
        "--horizontal",
        "--max-categories",
        "4",
        "--other-label",
        "Misc",
        "--title",
        "Horizontal Pareto",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
    assert!(stdout.contains("Misc"), "bucketed bar label override");
    assert!(
        stdout.contains(">100%<"),
        "secondary x-axis should reach 100%"
    );
}

#[test]
fn test_roc_near_scores_auc_label() {
    let tsv = "score\tlabel\n1\t1\n0.9999999999999998\t0\n";
    let (stdout, stderr, code) = run_with_stdin(
        &["roc", "--legend", "Classifier", "--auc-label", "--ci"],
        tsv,
    );
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Model  (AUC = 1.000)</text>"));
}

// ── logo ─────────────────────────────────────────────────────────────────────

/// FASTA through stdin (forced with --from) renders letter glyph paths.
#[test]
fn test_logo_fasta_stdin() {
    let fasta = ">s1\nACGT\n>s2\nACGT\n>s3\nACGA\n";
    let (stdout, stderr, code) = run_with_stdin(&["logo", "--from", "fasta"], fasta);
    assert_eq!(code, 0, "logo fasta exit code; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "should produce SVG");
    // Letters render as vector paths, not text glyphs.
    assert!(stdout.contains("<path"), "expected glyph outline paths");
    // Classic palette: conserved A column is green.
    assert!(
        stdout.contains("#009600") || stdout.contains("rgb(0,150,0)"),
        "expected classic-palette green for A"
    );
}

/// PWM file input with WebLogo-style letter headers.
#[test]
fn test_logo_pwm_file() {
    let (stdout, stderr, code) = run_with_file(&["logo", &data("logo.pwm")]);
    assert_eq!(code, 0, "logo pwm exit code; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"));
    assert!(stdout.contains("<path"));
}

/// --palette selects a logo preset; mono renders black letters.
#[test]
fn test_logo_palette_mono() {
    let (stdout, _, code) = run_with_file(&["logo", &data("logo.fasta"), "--palette", "mono"]);
    assert_eq!(code, 0);
    assert!(
        stdout.contains("#000000"),
        "mono palette should render black"
    );
}

/// An unknown --palette errors with the available preset names.
#[test]
fn test_logo_palette_unknown_errors() {
    let (_, stderr, code) =
        run_with_file(&["logo", &data("logo.fasta"), "--palette", "notapreset"]);
    assert_ne!(code, 0);
    assert!(stderr.contains("classic"), "error should list presets");
}

/// A --colors hex value with a multi-byte character is an error, not a panic.
#[test]
fn test_logo_colors_non_ascii_errors() {
    for colour in ["#é1234", "#1€45", "#1😀5"] {
        let spec = format!("A={colour}");
        let (_, stderr, code) =
            run_with_file(&["logo", &data("logo.fasta"), "--colors", spec.as_str()]);
        assert_eq!(code, 1, "{colour}: stderr: {stderr}");
        assert!(stderr.contains("bad hex byte"), "{colour}: {stderr}");
    }
}

/// Colour cells with a multi-byte character render to the terminal. The CSV
/// reader keeps U+00A0 padding, and the terminal backend trims it, so the
/// trimmed colour is 7 bytes long with the character across a hex digit.
#[test]
fn test_pie_terminal_non_ascii_color_cells() {
    let tsv = "label\tvalue\tcolor\na\t1\t\u{a0}#é1234\u{a0}\nb\t2\t#ab€c\nc\t3\t#336699\n";
    let (stdout, stderr, code) = run_with_stdin(
        &[
            "pie",
            "--color-col",
            "color",
            "--terminal",
            "--term-width",
            "40",
            "--term-height",
            "12",
        ],
        tsv,
    );
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(is_terminal_output(&stdout));
}

/// --reverse-complement on a protein alphabet is an error.
#[test]
fn test_logo_reverse_complement_protein_errors() {
    let (_, _, code) = run_with_file(&[
        "logo",
        &data("logo.pwm"),
        "--alphabet",
        "protein",
        "--reverse-complement",
    ]);
    assert_ne!(code, 0, "RC on protein should fail");
}

/// --start shifts the displayed x-axis labels.
#[test]
fn test_logo_start_offset() {
    let (stdout, _, code) = run_with_file(&["logo", &data("logo.fasta"), "--start", "500"]);
    assert_eq!(code, 0);
    assert!(
        stdout.contains(">500<"),
        "first position label should be 500"
    );
    assert!(
        stdout.contains(">509<"),
        "last position label should be 509 (10 positions from 500)"
    );
}

// ── misc ─────────────────────────────────────────────────────────────────────

#[test]
fn test_unknown_subcommand() {
    let (_, _, code) = run_with_file(&["notaplot"]);
    assert_ne!(code, 0, "unknown subcommand should exit with non-zero code");
}

fn assert_rejected(cases: Vec<(Vec<&str>, &str, &str)>) {
    for (args, input, message) in cases {
        let (stdout, stderr, code) = run_with_stdin(&args, input);
        assert_ne!(code, 0, "{args:?}");
        assert!(stdout.is_empty(), "{args:?}");
        assert!(stderr.contains(message), "{args:?}: {stderr}");
    }
}

#[test]
fn test_invalid_volcano_pvalues_are_rejected() {
    let volcano = [
        "volcano",
        "--name-col",
        "g",
        "--x-col",
        "fc",
        "--y-col",
        "p",
    ];
    assert_rejected(vec![
        (
            volcano.to_vec(),
            "g\tfc\tp\na\t1\t0.01\nb\t0.5\t-0.2\n",
            "Row 1: p-value -0.2 is outside [0, 1]",
        ),
        (
            volcano.to_vec(),
            "g\tfc\tp\na\t1\t0.01\nb\t0.5\t1.5\n",
            "Row 1: p-value 1.5 is outside [0, 1]",
        ),
        (
            [volcano.as_slice(), &["--pvalue-col-is-log"]].concat(),
            "g\tfc\tp\na\t1\t2\nb\t0.5\t-0.3\n",
            "Row 1: -log10(p) value -0.3 is negative",
        ),
    ]);
}

#[test]
fn test_invalid_manhattan_pvalues_are_rejected() {
    let manhattan = ["manhattan", "--chr-col", "chr", "--pvalue-col", "p"];
    assert_rejected(vec![
        (
            manhattan.to_vec(),
            "chr\tp\n1\t0.01\n2\t-0.3\n",
            "Row 1: p-value -0.3 is outside [0, 1]",
        ),
        (
            [manhattan.as_slice(), &["--pvalue-col-is-log"]].concat(),
            "chr\tp\n1\t2\n2\t-0.3\n",
            "Row 1: -log10(p) value -0.3 is negative",
        ),
    ]);
}

#[test]
fn test_invalid_pie_values_are_rejected() {
    let pie = ["pie", "--label-col", "l", "--value-col", "v"];
    assert_rejected(vec![
        (
            pie.to_vec(),
            "l\tv\na\t3\nb\t-1\n",
            "Row 1: pie value -1 is negative",
        ),
        (pie.to_vec(), "l\tv\na\t0\nb\t0\n", "pie values sum to zero"),
        (pie.to_vec(), "l\tv\n", "pie has no values to draw"),
        // `--count-by` cannot produce a negative or zero count, but a table with
        // no rows gives it nothing to count, which is the same empty pie.
        (
            vec!["pie", "--count-by", "l"],
            "l\tv\n",
            "pie has no values to draw",
        ),
    ]);
}

#[test]
fn test_upset_output_is_deterministic() {
    for sort in ["frequency", "natural"] {
        let args = ["upset", &data("upset.tsv"), "--sort", sort];
        let (first, stderr, code) = run_with_file(&args);
        assert_eq!(code, 0, "{stderr}");
        for _ in 0..4 {
            assert_eq!(run_with_file(&args).0, first, "--sort {sort}");
        }
    }
}

#[test]
fn test_upset_rejects_more_sets_than_the_mask_holds() {
    let matrix = |n: usize| {
        let header = (0..n)
            .map(|i| format!("S{i}"))
            .collect::<Vec<_>>()
            .join("\t");
        let row = vec!["1"; n].join("\t");
        format!("{header}\n{row}\n")
    };
    // 65 columns have no bit left to occupy; before the cap this panicked in a
    // debug build and silently folded set 64 onto set 0 in a release one.
    for n in [65, 66, 100] {
        let (stdout, stderr, code) = run_with_stdin(&["upset"], &matrix(n));
        assert_ne!(code, 0, "{n} columns");
        assert!(stdout.is_empty(), "{n} columns");
        assert!(stderr.contains("at most 64 sets"), "{n} columns: {stderr}");
    }
    // The limit itself still works.
    let (stdout, stderr, code) = run_with_stdin(&["upset"], &matrix(64));
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("<svg"));
}

// ── --signif ──────────────────────────────────────────────────────────────────

#[test]
fn box_signif_brackets_render_and_reject_bad_specs() {
    let input = "group\tvalue\nA\t1\nA\t2\nA\t3\nB\t4\nB\t5\nB\t6\nC\t2\nC\t3\nC\t4\n";
    let (out, err, code) = run_with_stdin(
        &[
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--signif",
            "A,B,0.0004",
            "--signif",
            "#0,#2,n.s.",
            "--signif-format",
            "both",
        ],
        input,
    );
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains(">*** (p = 0.0004)</text>"), "{out}");
    assert!(out.contains(">n.s.</text>"));

    let (_, err, code) = run_with_stdin(
        &[
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--signif",
            "A,B",
        ],
        input,
    );
    assert_ne!(code, 0);
    assert!(err.contains("three comma-separated fields"), "{err}");

    let (_, err, code) = run_with_stdin(
        &[
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--signif",
            "A,B,0.01",
            "--signif-format",
            "fancy",
        ],
        input,
    );
    assert_ne!(code, 0);
    assert!(err.contains("expected stars, p, or both"), "{err}");

    // The format is validated even when every P is verbatim text.
    let (_, err, code) = run_with_stdin(
        &[
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--signif",
            "A,B,n.s.",
            "--signif-format",
            "fancy",
        ],
        input,
    );
    assert_ne!(code, 0);
    assert!(err.contains("expected stars, p, or both"), "{err}");

    // `nan` parses as f64 but is not a p-value: drawn verbatim.
    let (out, err, code) = run_with_stdin(
        &[
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--signif",
            "A,B,nan",
        ],
        input,
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(">nan</text>"), "{out}");

    // Brackets follow --horizontal without any extra flag.
    let (out, err, code) = run_with_stdin(
        &[
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--horizontal",
            "--signif",
            "A,B,0.004",
        ],
        input,
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(">**</text>"), "{out}");
}

#[test]
fn signif_labels_may_contain_commas_and_unknown_groups_warn() {
    let input = "group\tvalue\nDay 1, fed\t1\nDay 1, fed\t2\nDay 1, fasted\t5\nDay 1, fasted\t6\nCtrl\t3\nCtrl\t4\n";
    let (out, err, code) = run_with_stdin(
        &[
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--signif",
            "Day 1, fed,Day 1, fasted,0.004",
            "--signif",
            "Ctrl,Day 1, fed,n.s., adj.",
        ],
        input,
    );
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains(">**</text>"), "{out}");
    // Verbatim P keeps its own comma.
    assert!(out.contains(">n.s., adj.</text>"), "{out}");
    assert!(!err.contains("warning"), "{err}");

    // A typo is skipped with a warning naming the groups.
    let (out, err, code) = run_with_stdin(
        &[
            "box",
            "--group-col",
            "group",
            "--value-col",
            "value",
            "--signif",
            "Ctrl,Day1,0.01",
            "--signif",
            "#0,#7,0.01",
        ],
        input,
    );
    assert_eq!(code, 0, "stderr: {err}");
    assert!(err.contains("no group named 'Day1'"), "{err}");
    assert!(err.contains("index #7 is out of range (3 groups)"), "{err}");
    assert!(err.contains("Day 1, fed"), "{err}");
    assert!(!out.contains(">*</text>"), "{out}");
}

// ── --x-break / --y-break ─────────────────────────────────────────────────────

#[test]
fn axis_break_flags_render_and_validate() {
    let input = "tissue\ttpm\nLiver\t8.2\nKidney\t6.9\nHeart\t5.1\nBrain\t7.4\nTestis\t940\n";
    let base = ["bar", "--label-col", "tissue", "--value-col", "tpm"];
    let mut args = base.to_vec();
    args.extend(["--y-break", "12,880"]);
    let (out, err, code) = run_with_stdin(&args, input);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(">900</text>") && out.contains(">10</text>"),
        "{out}"
    );
    assert!(!out.contains(">500</text>"));

    let mut args = base.to_vec();
    args.extend(["--y-break", "12,880,0.5"]);
    let (_, err, code) = run_with_stdin(&args, input);
    assert_eq!(code, 0, "{err}");

    for (spec, needle) in [
        ("12", "expected LO,HI"),
        ("880,12", "LO must be less than HI"),
        ("12,880,2", "SHARE must be between"),
        ("a,b", "is not a number"),
    ] {
        let mut args = base.to_vec();
        args.extend(["--y-break", spec]);
        let (_, err, code) = run_with_stdin(&args, input);
        assert_ne!(code, 0, "{spec} should fail");
        assert!(err.contains(needle), "{spec}: {err}");
    }

    let line_input = "day\tscore\n0\t1\n5\t3\n10\t6\n100\t9\n105\t7\n110\t6\n";
    let (out, err, code) = run_with_stdin(
        &["line", "--x", "day", "--y", "score", "--x-break", "12,98"],
        line_input,
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(">100</text>") && !out.contains(">50</text>"),
        "{out}"
    );
}

// ── quiver3d ─────────────────────────────────────────────────────────────────

#[test]
fn test_quiver3d_svg() {
    let (stdout, stderr, code) = run_with_file(&[
        "quiver3d",
        &data("quiver3d.tsv"),
        "--title",
        "3D Quiver",
        "--x-label",
        "x",
        "--y-label",
        "y",
        "--z-label",
        "z",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(stdout.starts_with("<svg"), "output should start with <svg");
    assert!(stdout.contains("3D Quiver"), "title should be rendered");
    // 64 arrows in the sample data, one closed seven-point <path> glyph each
    // (the box's back-pane fills are four-point paths and are excluded).
    let arrow_paths = stdout
        .split("<path")
        .skip(1)
        .filter(|c| {
            c.split("d=\"")
                .nth(1)
                .and_then(|s| s.split('"').next())
                .is_some_and(|d| d.matches(" L ").count() == 6)
        })
        .count();
    assert_eq!(arrow_paths, 64, "one path per arrow");
    assert!(
        stdout.contains("<line"),
        "SVG should contain line elements (box edges)"
    );
}

#[test]
fn test_quiver3d_named_columns_colormap_and_colorbar() {
    let (stdout, stderr, code) = run_with_file(&[
        "quiver3d",
        &data("quiver3d.tsv"),
        "--x-col",
        "x",
        "--y-col",
        "y",
        "--z-col",
        "z",
        "--u-col",
        "u",
        "--v-col",
        "v",
        "--w-col",
        "w",
        "--colormap",
        "viridis",
        "--colorbar-label",
        "Speed",
        "--pivot",
        "middle",
        "--depth-shade",
    ]);
    assert_eq!(code, 0, "exit code should be 0; stderr: {stderr}");
    assert!(
        stdout.contains("Speed"),
        "colorbar label should be rendered"
    );
    assert!(
        stdout.contains("fill-opacity"),
        "--depth-shade should emit per-arrow opacity"
    );
}

#[test]
fn test_quiver3d_rejects_arrow_scale_with_auto_scale() {
    let (_stdout, stderr, code) = run_with_file(&[
        "quiver3d",
        &data("quiver3d.tsv"),
        "--arrow-scale",
        "0.5",
        "--auto-scale",
        "0.8",
    ]);
    assert_ne!(code, 0, "conflicting scale flags should be rejected");
    assert!(
        stderr.contains("cannot be used with") || stderr.contains("conflicts"),
        "stderr should explain the conflict: {stderr}"
    );
}

// ── kuva palettes ──────────────────────────────────────────────────────────

#[test]
fn palettes_plain_lists_every_name_with_hex() {
    // Piped stdout means no colour: names and hex codes only, no escapes.
    let (out, err, code) = run_with_stdin(&["palettes"], "");
    assert_eq!(code, 0, "stderr: {err}");
    assert!(
        !out.contains('\x1b'),
        "piped output must not contain ANSI escapes"
    );
    for name in [
        "category10",
        "okabe-ito",
        "tol-muted",
        "casa-natal",
        "deuteranopia",
    ] {
        assert!(out.contains(name), "missing {name}:\n{out}");
    }
    assert!(out.contains("#E69F00"), "wong's first colour as hex");
    assert!(
        !out.contains("viridis"),
        "colormaps only with --colormaps/--all"
    );
}

#[test]
fn palettes_all_includes_colormaps_and_logo_schemes() {
    let (out, _, code) = run_with_stdin(&["palettes", "--all"], "");
    assert_eq!(code, 0);
    for name in [
        "category10",
        "viridis",
        "red-blue",
        "sinebow",
        "shapely",
        "mono",
    ] {
        assert!(out.contains(name), "missing {name}");
    }
    // Every colormap shows sampled stops; viridis starts at #440154.
    assert!(out.contains("#440154"));
    assert!(out.contains("A=#009600"), "classic DNA logo colours");
}

#[test]
fn palettes_color_always_emits_truecolor_swatches() {
    let (out, _, code) = run_with_stdin(&["palettes", "wong", "--color", "always"], "");
    assert_eq!(code, 0);
    assert!(
        out.contains("\x1b[38;2;230;159;0m"),
        "wong orange as 24-bit colour"
    );
}

#[test]
fn palettes_named_lookup_across_lists() {
    let (out, _, code) = run_with_stdin(&["palettes", "ltc-paloma", "RdBu", "taylor"], "");
    assert_eq!(code, 0);
    assert!(out.contains("paloma"));
    assert!(
        out.contains("red-blue"),
        "ColorBrewer code resolves to its canonical name"
    );
    assert!(out.contains("taylor"));
}

#[test]
fn palettes_unknown_name_fails() {
    let (_, err, code) = run_with_stdin(&["palettes", "not-a-palette"], "");
    assert_ne!(code, 0);
    assert!(
        err.contains("not-a-palette") && err.contains("kuva palettes --all"),
        "{err}"
    );
}

#[test]
fn unknown_palette_flag_warns_and_points_at_palettes() {
    let (out, err, code) = run_with_stdin(
        &[
            "pie",
            "--label-col",
            "0",
            "--value-col",
            "1",
            "--palette",
            "nopenope",
        ],
        "a\t1\nb\t2\n",
    );
    assert_eq!(code, 0, "an unknown palette falls back to the default");
    assert!(out.contains("<svg"));
    assert!(
        err.contains("unknown palette 'nopenope'") && err.contains("kuva palettes"),
        "{err}"
    );
}

// ── histogram --density (#133) ─────────────────────────────────────────────

#[test]
fn histogram_density_scales_to_unit_area() {
    // 4 samples over [0, 4] in 4 bins of width 1: each bar is 1 / (4 * 1) = 0.25.
    let (out, err, code) = run_with_stdin(
        &[
            "histogram",
            "--bins",
            "4",
            "--density",
            "--no-header",
            "--y-tick-format",
            "fixed:2",
        ],
        "0.5\n1.5\n2.5\n3.5\n",
    );
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains(">0.25<"), "density tick at 0.25:\n{out}");
}

#[test]
fn histogram_density_conflicts_with_normalize() {
    let (_, err, code) = run_with_stdin(&["histogram", "--density", "--normalize"], "1\n2\n");
    assert_ne!(code, 0);
    assert!(
        err.contains("--normalize") && err.contains("--density"),
        "{err}"
    );
}

/// `-o x.svgz` writes the same SVG as `-o x.svg`, gzipped.
#[cfg(feature = "svgz")]
#[test]
fn test_output_svgz_is_gzipped_svg() {
    use std::io::Read;
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let svg_path = output_path("same.svg");
    let svgz_path = output_path("same.svgz");
    let (_, stderr, code) = run_with_stdin(&["scatter", "-o", svg_path.to_str().unwrap()], tsv);
    assert_eq!(code, 0, "{stderr}");
    let (_, stderr, code) = run_with_stdin(&["scatter", "-o", svgz_path.to_str().unwrap()], tsv);
    assert_eq!(code, 0, "{stderr}");

    let gz = fs::read(&svgz_path).unwrap();
    assert_eq!(&gz[..2], &[0x1f, 0x8b], "gzip magic");
    let mut inflated = String::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_string(&mut inflated)
        .unwrap();
    assert_eq!(inflated, fs::read_to_string(&svg_path).unwrap());
    let _ = fs::remove_file(&svg_path);
    let _ = fs::remove_file(&svgz_path);
}

/// `-o x.html` writes a self-contained page: one compressed figure plus the loader, titled by
/// `--title` and with a download named after the file.
#[cfg(feature = "svgz")]
#[test]
fn test_output_html_is_a_standalone_page() {
    let tsv = "x\ty\n1\t2\n3\t4\n";
    let path = output_path("figure.html");
    let (_, stderr, code) = run_with_stdin(
        &[
            "scatter",
            "--title",
            "My <plot>",
            "-o",
            path.to_str().unwrap(),
        ],
        tsv,
    );
    assert_eq!(code, 0, "{stderr}");
    let page = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_file(&path);
    assert!(page.starts_with("<!DOCTYPE html>"));
    assert!(
        page.contains("<title>My &lt;plot&gt;</title>"),
        "title escaped"
    );
    assert_eq!(page.matches("class=\"kuva-figure\"").count(), 1);
    assert!(page.contains("DecompressionStream"));
    let stem = path.file_stem().unwrap().to_str().unwrap();
    assert!(page.contains(&format!("download=\"{stem}.svg\"")));
}

/// Rect batching is on by default (heatmap cells become per-colour paths) and
/// `--no-rect-batching` restores one `<rect>` per cell.
#[test]
fn test_no_rect_batching_flag() {
    let tsv = "row\ta\tb\tc\nr1\t1\t2\t1\nr2\t2\t1\t2\nr3\t1\t2\t1\n";
    let (batched, stderr, code) = run_with_stdin(&["heatmap"], tsv);
    assert_eq!(code, 0, "{stderr}");
    let (plain, stderr, code) = run_with_stdin(&["heatmap", "--no-rect-batching"], tsv);
    assert_eq!(code, 0, "{stderr}");
    assert!(batched.len() < plain.len());
    assert!(
        plain.matches("<rect").count() >= batched.matches("<rect").count() + 9 - 2,
        "nine cells in two colours"
    );
}

/// Data cells with terminal control characters must not reach stdout (SVG) or stderr (errors).
#[test]
fn control_characters_in_data_never_reach_the_terminal() {
    let unsafe_char = |s: &str| {
        s.chars()
            .find(|&c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    };
    let label = "x\u{1b}]0;pwned\u{7}\u{9b}2J\u{7f}";

    let input = format!("category\tcount\n{label}\t3\nb\t4\n");
    let (stdout, stderr, code) = run_with_stdin(
        &["bar", "--label-col", "category", "--value-col", "count"],
        &input,
    );
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("<svg"));
    assert_eq!(
        unsafe_char(&stdout),
        None,
        "control character in SVG on stdout"
    );

    let input = format!("category\tcount\na\t{label}\n");
    let (_, stderr, code) = run_with_stdin(
        &["bar", "--label-col", "category", "--value-col", "count"],
        &input,
    );
    assert_ne!(code, 0);
    assert!(stderr.contains("cannot parse"), "{stderr}");
    assert_eq!(
        unsafe_char(&stderr),
        None,
        "control character in error: {stderr:?}"
    );
    assert!(
        stderr.contains(r"\u{1b}"),
        "expected a visible escape: {stderr}"
    );
}

#[test]
fn test_bar_rejects_non_finite_baseline() {
    let input = "category\tcount\nA\t10\nB\t20\n";
    for bad in ["NaN", "inf", "-inf"] {
        let (_, stderr, code) = run_with_stdin(
            &[
                "bar",
                "--label-col",
                "category",
                "--value-col",
                "count",
                "--baseline",
                bad,
            ],
            input,
        );
        assert_ne!(code, 0, "expected --baseline {bad} to fail");
        assert!(
            stderr.contains("--baseline") && stderr.contains("must be finite"),
            "unexpected stderr for --baseline {bad}: {stderr}"
        );
    }
}
