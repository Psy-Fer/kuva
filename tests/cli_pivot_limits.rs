//! Long-format pivots build a dense matrix of distinct rows by distinct
//! columns, so each input line can add a row and a column and the matrix grows
//! with the square of the input. `heatmap --long-format`, `rose --group-by`
//! and `surface3d` now refuse a pivot over the 1,000,000-cell limit before
//! allocating it. kuva runs here under a 1 GB address-space limit, so a
//! regression fails on the allocation instead of filling memory.
#![cfg(unix)]

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Runs kuva on `input` under a 1 GB memory limit; returns (success, stdout,
/// stderr). Fails if it takes longer than 60 s.
fn run(args: &[&str], input: String) -> (bool, String, String) {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg("ulimit -v 1000000; exec \"$0\" \"$@\"")
        .arg(env!("CARGO_BIN_EXE_kuva"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn kuva");
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out = std::thread::spawn(move || {
        let mut b = Vec::new();
        stdout.read_to_end(&mut b).map(|_| b)
    });
    let err = std::thread::spawn(move || {
        let mut b = Vec::new();
        stderr.read_to_end(&mut b).map(|_| b)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if start.elapsed() > Duration::from_secs(60) {
            child.kill().ok();
            panic!("kuva {args:?} took longer than 60 s");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // kuva may exit before reading all of stdin.
    let _ = writer.join().unwrap();
    let out = String::from_utf8_lossy(&out.join().unwrap().unwrap()).into_owned();
    let err = String::from_utf8_lossy(&err.join().unwrap().unwrap()).into_owned();
    (status.success(), out, err)
}

/// 20,000 lines, each with its own row and column key: a 4 x 10^8 cell pivot.
fn distinct_triples() -> String {
    let mut t = String::from("a\tb\tv\n");
    for i in 0..20_000 {
        t.push_str(&format!("{i}\t{}\t1\n", i + 100_000));
    }
    t
}

fn assert_refused(args: &[&str], input: String) {
    let (ok, out, err) = run(args, input);
    assert!(!ok, "{args:?} succeeded");
    assert!(out.is_empty());
    assert!(err.contains("over the 1000000 cell limit"), "{err}");
    assert!(err.contains("20000 x 20000"), "{err}");
}

#[test]
fn heatmap_long_format_pivot_is_limited() {
    assert_refused(&["heatmap", "--long-format"], distinct_triples());
}

#[test]
fn rose_group_by_pivot_is_limited() {
    assert_refused(
        &["rose", "--label", "a", "--group-by", "b", "--value", "v"],
        distinct_triples(),
    );
}

#[test]
fn surface3d_pivot_is_limited() {
    assert_refused(
        &["surface3d", "--x", "a", "--y", "b", "--z", "v"],
        distinct_triples(),
    );
}

#[test]
fn ordinary_pivots_still_render() {
    let mut t = String::from("a\tb\tv\n");
    for r in 0..20 {
        for c in 0..30 {
            t.push_str(&format!("{r}\t{c}\t{}\n", r * c));
        }
    }
    for args in [
        &["heatmap", "--long-format"][..],
        &["rose", "--label", "a", "--group-by", "b", "--value", "v"],
        &["surface3d", "--x", "a", "--y", "b", "--z", "v"],
    ] {
        let (ok, out, err) = run(args, t.clone());
        assert!(ok, "{args:?}: {err}");
        assert!(out.contains("<svg"), "{args:?}");
    }
}

/// `bar --color-by` input with `n` distinct labels and one series each, plus
/// one line that gives the first label a second series when `extra` is set.
fn bar_color_by_input(n: usize, extra: bool) -> String {
    let mut t = String::from("label\tvalue\tseries\n");
    for i in 0..n {
        t.push_str(&format!("L{i}\t1\tS{i}\n"));
    }
    if extra {
        t.push_str("L0\t2\tExtra\n");
    }
    t
}

#[test]
fn bar_color_by_grid_is_limited() {
    // One bar per label and series, absent pairs included: 20,000 x 20,001.
    let args = [
        "bar",
        "--label-col",
        "label",
        "--value-col",
        "value",
        "--color-by",
        "series",
    ];
    let (ok, out, err) = run(&args, bar_color_by_input(20_000, true));
    assert!(!ok, "succeeded");
    assert!(out.is_empty());
    assert!(err.contains("over the 1000000 cell limit"), "{err}");
    assert!(err.contains("20000 x 20001"), "{err}");
}

#[test]
fn bar_color_by_one_series_per_label_still_renders() {
    // Every label has exactly one series, so each label gets one bar and no
    // grid is built. Finding which series a label has took a scan of every
    // series per label.
    let args = [
        "bar",
        "--label-col",
        "label",
        "--value-col",
        "value",
        "--color-by",
        "series",
    ];
    let (ok, out, err) = run(&args, bar_color_by_input(20_000, false));
    assert!(ok, "{err}");
    assert!(out.contains("L19999"));
}

#[test]
fn grouping_a_table_with_a_wide_header_does_not_copy_it_per_group() {
    // A 100,000-cell header over 100,000 one-cell rows with distinct keys.
    // Every group used to get its own copy of the header (10^10 strings), so
    // kuva ran out of memory before it reached the missing value column.
    let mut t = String::new();
    for i in 0..100_000 {
        t.push_str(if i == 0 { "h0" } else { "\th" });
        if i > 0 {
            t.push_str(&i.to_string());
        }
    }
    t.push('\n');
    for i in 0..100_000 {
        t.push_str(&format!("k{i}\n"));
    }
    let (ok, _, err) = run(&["strip", "--group-col", "h0", "--value-col", "h1"], t);
    assert!(!ok);
    assert!(err.contains("no column at index 1"), "{err}");
}

/// x/group/y rows: one group with `n` x values, then `n` groups of one row.
/// Each group was laid out at every x of the first group: n x n points.
fn one_long_group_many_short(n: usize) -> String {
    let mut t = String::from("x\tgroup\ty\n");
    for i in 0..n {
        t.push_str(&format!("{i}\tbig\t{}\n", i % 7));
    }
    for i in 0..n {
        t.push_str(&format!("{i}\tg{i}\t1\n"));
    }
    t
}

#[test]
fn stacked_area_with_ragged_groups_renders() {
    // 20,001 series over 20,000 x values was 4 x 10^8 points and gigabytes
    // of path data; a short series is now drawn only over its own rows.
    let (ok, out, err) = run(&["stacked-area"], one_long_group_many_short(20_000));
    assert!(ok, "{err}");
    assert!(out.contains("<svg"));
    assert!(out.len() < 200 << 20, "{} bytes", out.len());
}

#[test]
fn streamgraph_with_ragged_groups_is_refused() {
    let (ok, out, err) = run(&["streamgraph"], one_long_group_many_short(20_000));
    assert!(!ok, "succeeded");
    assert!(out.is_empty());
    assert!(
        err.contains("20001 groups x 20000 x values = 400020000 cells"),
        "{err}"
    );
    assert!(err.contains("over the 2000000 cell limit"), "{err}");

    // Rectangular input still renders.
    let mut t = String::from("x\tgroup\ty\n");
    for g in 0..5 {
        for i in 0..50 {
            t.push_str(&format!("{i}\tg{g}\t{}\n", (i + g) % 9 + 1));
        }
    }
    for cmd in ["streamgraph", "stacked-area"] {
        let (ok, out, err) = run(&[cmd], t.clone());
        assert!(ok, "{cmd}: {err}");
        assert!(out.contains("<svg"), "{cmd}");
    }
}

#[test]
fn bump_pivot_is_limited() {
    // Every line names a new series and a new time point: a 20,000 x 20,000
    // grid, and the time labels were found with a scan per line.
    assert_refused(&["bump"], distinct_triples());
    let mut t = String::from("series\ttime\trank\n");
    for s in 0..10 {
        for time in 0..20 {
            t.push_str(&format!("s{s}\tt{time}\t{}\n", (s + time) % 10 + 1));
        }
    }
    let (ok, out, err) = run(&["bump"], t);
    assert!(ok, "{err}");
    assert!(out.contains("<svg"));
}
