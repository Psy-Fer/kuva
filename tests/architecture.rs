//! Architectural boundary tests.
//!
//! Ensures the one-way dependency rule `plot → render` is not violated:
//! plot modules must never import from the render layer. Also checks that no
//! float comparison in `src/` unwraps `partial_cmp` (see
//! `no_unwrapped_partial_cmp`).

use std::fs;
use std::path::Path;

/// Known violations that predate this test.  Each entry is a filename
/// (relative to `src/plot/`) paired with the violating import fragment.
/// Shrink this list over time — never grow it.
const ALLOWED: &[(&str, &str)] = &[
    ("manhattan.rs", "crate::render::palette::Palette"),
    ("mosaic.rs", "crate::render::palette::Palette"),
    ("sankey.rs", "crate::render::layout::TickFormat"),
    ("venn.rs", "crate::render::palette::Palette"),
    ("parallel.rs", "crate::render::palette::Palette"),
    ("phylo.rs", "crate::render::render_utils::upgma"),
    ("phylo.rs", "crate::render::render_utils::linkage_to_nodes"),
];

fn is_allowed(file_name: &str, line: &str) -> bool {
    ALLOWED
        .iter()
        .any(|(f, import)| file_name == *f && line.contains(import))
}

#[test]
fn plot_modules_must_not_import_from_render() {
    let plot_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/plot");
    let mut violations = Vec::new();

    for entry in fs::read_dir(&plot_dir).expect("cannot read src/plot/") {
        let entry = entry.unwrap();
        let path = entry.path();

        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }

        let file_name = path.file_name().unwrap().to_str().unwrap();
        let contents = fs::read_to_string(&path).unwrap();

        for (line_no, line) in contents.lines().enumerate() {
            let trimmed = line.trim();

            // Skip doc comments and regular comments
            if trimmed.starts_with("///") || trimmed.starts_with("//") {
                continue;
            }

            if trimmed.contains("crate::render") && !is_allowed(file_name, trimmed) {
                violations.push(format!(
                    "  src/plot/{}:{}: {}",
                    file_name,
                    line_no + 1,
                    trimmed,
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "\nArchitecture violation: plot modules must not import from render.\n\
         The dependency flows Plot → Render, never backwards.\n\
         Config/data types needed by both layers belong in src/plot/.\n\n{}\n",
        violations.join("\n"),
    );
}

/// Every `.rs` file under `dir`, recursively, in sorted order.
fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Byte offsets of every `partial_cmp(...)` call in `code` followed by
/// `.unwrap`, `.unwrap_or` or `.expect`, with whitespace removed first so a
/// call split over lines is found too.
fn unwrapped_partial_cmps(code: &str) -> Vec<String> {
    let flat: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let mut hits = Vec::new();
    let mut from = 0;
    while let Some(i) = flat[from..].find("partial_cmp(") {
        let open = from + i + "partial_cmp".len();
        let mut depth = 0usize;
        let mut close = None;
        for (k, c) in flat[open..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + k);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else { break };
        let rest = &flat[close + 1..];
        if rest.starts_with(".unwrap") || rest.starts_with(".expect") {
            let start = flat[..from + i]
                .char_indices()
                .rev()
                .nth(40)
                .map_or(0, |(k, _)| k);
            let end = (close + 30).min(flat.len());
            let end = (end..=flat.len())
                .find(|&e| flat.is_char_boundary(e))
                .unwrap();
            hits.push(flat[start..end].to_string());
        }
        from = close + 1;
    }
    hits
}

/// A sort comparator built from `partial_cmp(..).unwrap()` panics on NaN, and
/// one built from `partial_cmp(..).unwrap_or(Equal)` is not a total order, so
/// the std sorts may panic or give an order that depends on the input order.
/// Use `NanCmp::nan_cmp` or `f64::total_cmp` instead. This checks the source
/// for the pattern itself, since a render that finishes on NaN input doesn't
/// show the comparator is sound.
#[test]
fn no_unwrapped_partial_cmp() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 50, "found only {} source files", files.len());
    let mut violations = Vec::new();
    for path in files {
        // `nan_cmp` itself: `unwrap_or_else` there orders the NaN cases.
        if path.ends_with("plot/nan_cmp.rs") {
            continue;
        }
        let code: String = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for hit in unwrapped_partial_cmps(&code) {
            violations.push(format!("  {}: ...{hit}...", path.display()));
        }
    }
    assert!(
        violations.is_empty(),
        "partial_cmp unwrapped (use nan_cmp or total_cmp):\n{}",
        violations.join("\n")
    );
}

#[test]
fn the_partial_cmp_scan_finds_split_calls() {
    let code = "v.sort_by(|a, b| a\n    .partial_cmp(&b.f(1))\n    .unwrap_or(Equal));\n\
                w.sort_by(|a, b| a.partial_cmp(b).expect(\"x\"));\n\
                let ok = a.partial_cmp(&b) == Some(Less);\n\
                let ok2 = matches!(a.partial_cmp(&b), None);";
    assert_eq!(unwrapped_partial_cmps(code).len(), 2);
}
