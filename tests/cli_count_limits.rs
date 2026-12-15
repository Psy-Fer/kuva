//! The CLI count flags (`--bins`, `--bins-x`/`--bins-y`, `--levels`,
//! `--n-bands`, `--theta-divisions`, `--grid-lines`, and waffle
//! `--rows`/`--cols`) each size a loop or an allocation. They took any
//! `usize` (or `u32`), so one large number used memory and CPU until kuva was
//! killed, and `hist2d --bins-x 0` panicked. Each is now checked against a
//! limit before any data is read. kuva runs here under a 1 GB address-space
//! limit, so a regression fails on the allocation instead of filling memory.
#![cfg(unix)]

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX: &str = "18446744073709551615";

fn data(name: &str) -> String {
    format!("{}/examples/data/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Runs kuva under a 1 GB memory limit; returns (success, stdout, stderr).
/// Fails if it takes longer than 60 s.
fn run(args: &[String]) -> (bool, String, String) {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg("ulimit -v 1000000; exec \"$0\" \"$@\"")
        .arg(env!("CARGO_BIN_EXE_kuva"))
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn kuva");
    // Read both pipes while waiting, or a large SVG fills the pipe and kuva
    // blocks on the write.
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
        std::thread::sleep(Duration::from_millis(20));
    };
    let out = String::from_utf8_lossy(&out.join().unwrap().unwrap()).into_owned();
    let err = String::from_utf8_lossy(&err.join().unwrap().unwrap()).into_owned();
    (status.success(), out, err)
}

/// One subcommand invocation that renders `file` with default settings, and
/// the count flags it takes, each with its lowest and highest accepted value.
struct Case {
    base: &'static [&'static str],
    file: &'static str,
    flags: &'static [(&'static str, usize, usize)],
}

const CASES: &[Case] = &[
    Case {
        base: &["histogram", "--value-col", "value"],
        file: "histogram.tsv",
        flags: &[("--bins", 1, 10_000)],
    },
    Case {
        base: &["hist2d", "--x", "x", "--y", "y"],
        file: "hist2d.tsv",
        flags: &[("--bins-x", 1, 1_000_000), ("--bins-y", 1, 1_000_000)],
    },
    Case {
        base: &["contour", "--x", "x", "--y", "y", "--z", "density"],
        file: "contour.tsv",
        flags: &[("--levels", 1, 1000)],
    },
    Case {
        base: &[
            "horizon",
            "--x-col",
            "week",
            "--value-col",
            "value",
            "--group-col",
            "series",
        ],
        file: "horizon.tsv",
        flags: &[("--n-bands", 1, 1000)],
    },
    Case {
        base: &["polar", "--r", "r", "--theta", "theta"],
        file: "polar.tsv",
        flags: &[("--theta-divisions", 0, 1000)],
    },
    Case {
        base: &[
            "radar",
            "--axes",
            "Sensitivity",
            "Specificity",
            "Precision",
            "F1",
            "AUC",
        ],
        file: "radar.tsv",
        flags: &[("--grid-lines", 0, 1000)],
    },
    Case {
        base: &["rose", "--label", "direction", "--value", "high_speed"],
        file: "rose.tsv",
        flags: &[("--grid-lines", 0, 1000)],
    },
    Case {
        base: &["ternary", "--a", "a", "--b", "b", "--c", "c"],
        file: "ternary.tsv",
        flags: &[("--grid-lines", 0, 1000)],
    },
    Case {
        base: &["scatter3d", "--x", "x", "--y", "y", "--z", "z"],
        file: "scatter3d.tsv",
        flags: &[("--grid-lines", 0, 1000)],
    },
    Case {
        base: &["surface3d", "--x", "x", "--y", "y", "--z", "z"],
        file: "surface3d.tsv",
        flags: &[("--grid-lines", 0, 1000)],
    },
    Case {
        base: &["quiver3d"],
        file: "quiver3d.tsv",
        flags: &[("--grid-lines", 0, 1000)],
    },
];

fn args(case: &Case, extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = case.base.iter().map(|s| s.to_string()).collect();
    a.insert(1, data(case.file));
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}

#[test]
fn huge_and_out_of_range_counts_are_refused() {
    for case in CASES {
        for &(flag, lo, hi) in case.flags {
            let mut bad = vec![MAX.to_string(), (hi + 1).to_string()];
            if lo > 0 {
                bad.push((lo - 1).to_string());
            }
            for v in &bad {
                let (ok, _, err) = run(&args(case, &[flag, v]));
                assert!(!ok, "{} {flag} {v} was accepted", case.base[0]);
                assert!(
                    err.contains(&format!("must be a whole number from {lo} to {hi}")),
                    "{} {flag} {v}: {err}",
                    case.base[0]
                );
            }
        }
    }
}

#[test]
fn counts_at_the_limits_still_render() {
    for case in CASES {
        for &(flag, lo, hi) in case.flags {
            // hist2d checks the product of its two flags as well, so the other
            // axis is left at its default only when it fits.
            let other: &[&str] = match flag {
                "--bins-x" => &["--bins-y", "1"],
                "--bins-y" => &["--bins-x", "1"],
                _ => &[],
            };
            for v in [lo, hi] {
                let v = v.to_string();
                let mut extra = vec![flag, v.as_str()];
                extra.extend_from_slice(other);
                let (ok, out, err) = run(&args(case, &extra));
                assert!(ok, "{} {flag} {v}: {err}", case.base[0]);
                assert!(out.contains("<svg"), "{} {flag} {v}", case.base[0]);
            }
        }
    }
}

#[test]
fn hist2d_limits_the_product_of_its_bin_counts() {
    let case = &CASES[1];
    let (ok, _, err) = run(&args(case, &["--bins-x", "1000", "--bins-y", "1001"]));
    assert!(!ok);
    assert!(
        err.contains("--bins-x 1000 by --bins-y 1001 is over the 1000000 bin limit"),
        "{err}"
    );
    assert!(!err.contains("panicked"), "{err}");
    let (ok, out, err) = run(&args(case, &["--bins-x", "1000", "--bins-y", "1000"]));
    assert!(ok, "{err}");
    assert!(out.contains("<svg"));
}

#[test]
fn waffle_grids_over_the_cell_limit_are_refused() {
    let base = |rows: &str, cols: &str| -> Vec<String> {
        [
            "waffle",
            &data("waffle.tsv"),
            "--label-col",
            "category",
            "--value-col",
            "value",
            "--rows",
            rows,
            "--cols",
            cols,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    };
    for (rows, cols) in [
        ("4294967295", "4294967295"),
        ("1000", "1001"),
        ("1000001", "1"),
    ] {
        let (ok, _, err) = run(&base(rows, cols));
        assert!(!ok, "{rows} x {cols} was accepted");
        assert!(
            err.contains(&format!(
                "a waffle grid of {rows} x {cols} cells is over the 1000000 cell limit"
            )),
            "{err}"
        );
    }
    for (rows, cols) in [("10", "10"), ("5", "20")] {
        let (ok, out, err) = run(&base(rows, cols));
        assert!(ok, "{err}");
        assert!(out.contains("<svg"));
    }
}
