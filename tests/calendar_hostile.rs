//! Calendar periods whose end is before their start, or whose dates do not
//! parse. A reversed period made the day count wrap to about 4.29 billion,
//! which overflowed in debug builds and gave a canvas hundreds of millions of
//! pixels wide in release builds.

mod hostile;

use kuva::plot::calendar::{CalendarPlot, MAX_CALENDAR_DAYS, MAX_PERIOD_WARNINGS};
use kuva::render::render::{render_calendar, Scene};
use kuva::render::{layout::Layout, plots::Plot};

fn render(plot: CalendarPlot) -> Scene {
    hostile::bounded(64 << 20, move || {
        let layout = Layout::auto_from_plots(&[Plot::Calendar(plot.clone())]);
        render_calendar(plot, layout)
    })
}

fn skipped(scene: &Scene) -> Vec<&str> {
    scene
        .warnings
        .iter()
        .filter(|w| w.code == "calendar.period_skipped")
        .map(|w| w.message.as_str())
        .collect()
}

#[test]
fn a_reversed_date_range_is_skipped_with_a_warning() {
    let plot = CalendarPlot::new()
        .with_events(["2024-03-01"])
        .with_date_range("2024-06-01", "2024-01-01");
    let err = plot.check_periods().unwrap_err();
    assert!(
        err.contains("end date 2024-01-01 is before start date 2024-06-01"),
        "{err}"
    );

    let scene = render(plot);
    // An ordinary calendar size, not one sized from a wrapped day count.
    assert!(scene.width < 2_000.0, "width {}", scene.width);
    assert!(scene.height < 2_000.0, "height {}", scene.height);
    let msgs = skipped(&scene);
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("'2024'"), "{}", msgs[0]);
    assert!(msgs[0].contains("not drawn"), "{}", msgs[0]);
}

#[test]
fn bad_periods_are_left_out_and_good_ones_drawn() {
    let good = ("Q1", "2024-01-01", "2024-03-31");
    let mixed = CalendarPlot::new()
        .with_events(["2024-02-01"])
        .with_periods([
            ("backwards", "2025-01-01", "2024-01-01"),
            good,
            ("typo", "2024-13-01", "2024-12-31"),
        ]);
    let only_good = CalendarPlot::new()
        .with_events(["2024-02-01"])
        .with_periods([good]);

    let err = mixed.check_periods().unwrap_err();
    assert!(err.contains("'backwards'"), "{err}");
    assert!(only_good.check_periods().is_ok());

    let scene = render(mixed);
    let reference = render(only_good);
    assert_eq!(
        (scene.width, scene.height),
        (reference.width, reference.height)
    );
    assert_eq!(scene.elements.len(), reference.elements.len());
    let msgs = skipped(&scene);
    assert_eq!(msgs.len(), 2, "{msgs:?}");
    assert!(msgs[0].contains("'backwards'") && msgs[0].contains("before start date"));
    assert!(msgs[1].contains("'typo'") && msgs[1].contains("start date '2024-13-01'"));
    assert!(reference.warnings.is_empty());
}

#[test]
fn a_one_day_period_is_valid() {
    let plot = CalendarPlot::new().with_events(["2024-05-05"]).with_period(
        "day",
        "2024-05-05",
        "2024-05-05",
    );
    assert!(plot.check_periods().is_ok());
    let scene = render(plot);
    assert!(scene.warnings.is_empty());
    assert!(scene.width < 2_000.0);
}

#[cfg(feature = "cli")]
#[test]
fn cli_rejects_a_reversed_range() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut child = Command::new(env!("CARGO_BIN_EXE_kuva"))
        .args(["calendar", "--start", "2024-06-01", "--end", "2024-01-01"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn kuva");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"date\tvalue\n2024-03-01\t1\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "stderr: {stderr}");
    assert!(stderr.contains("before start date"), "stderr: {stderr}");
    assert!(out.stdout.is_empty());
}

/// A skipped period's label and dates are quoted in the warning, which the CLI
/// and the one-call helpers print on stderr. Control characters in them must
/// not reach the terminal as-is: they could start a fake line, move the cursor
/// or set the window title.
#[test]
fn control_characters_in_period_text_are_escaped_in_the_warning() {
    let label = "Q1\u{1b}]0;title\u{7}\r\nkuva: warning: fake";
    let plot = CalendarPlot::new().with_events(["2024-02-01"]).with_period(
        label,
        "2024-13-01\u{1b}[2J",
        "2024-03-31",
    );
    let scene = render(plot);
    let msgs = skipped(&scene);
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    let m = msgs[0];
    assert!(!m.chars().any(char::is_control), "{m:?}");
    assert!(
        m.contains("Q1\\u{1b}]0;title\\u{7}\\u{d}\\u{a}kuva: warning: fake"),
        "{m:?}"
    );
    assert!(m.contains("2024-13-01\\u{1b}[2J"), "{m:?}");
    // Display is what the printers use.
    let shown = scene.warnings[0].to_string();
    assert!(!shown.chars().any(char::is_control), "{shown:?}");
}

#[test]
fn render_warning_new_escapes_control_characters() {
    use kuva::render::render::RenderWarning;
    let w = RenderWarning::new("x.y", "a\tb\nc\u{7f}d\u{85}e é");
    assert_eq!(w.message, "a\\u{9}b\\u{a}c\\u{7f}d\\u{85}e é");
    // Text without control characters is kept as given.
    let plain = "period 'Q1' (2024-01-01 to 2024-03-31)";
    assert_eq!(RenderWarning::new("x.y", plain).message, plain);
}

#[test]
fn many_bad_periods_give_a_short_report() {
    // Each rejected period used to add its own warning, and `Scene::warn`
    // checks every earlier warning for a duplicate, so 200,000 periods took
    // about 2 * 10^10 string comparisons.
    let n = 200_000;
    let periods: Vec<(String, String, String)> = (0..n)
        .map(|i| {
            (
                format!("p{i}"),
                "2024-02-30".to_string(),
                "2024-03-01".to_string(),
            )
        })
        .collect();
    let plot = CalendarPlot::new()
        .with_events(["2024-02-01"])
        .with_periods(periods);
    let scene = render(plot);
    let msgs = skipped(&scene);
    assert_eq!(msgs.len(), MAX_PERIOD_WARNINGS + 1, "{:?}", &msgs[..3]);
    assert!(msgs[0].contains("'p0'"), "{}", msgs[0]);
    assert!(msgs[MAX_PERIOD_WARNINGS - 1].contains(&format!("'p{}'", MAX_PERIOD_WARNINGS - 1)));
    let last = msgs[MAX_PERIOD_WARNINGS];
    assert!(
        last.starts_with(&format!("{} more periods ", n - MAX_PERIOD_WARNINGS)),
        "{last}"
    );
}

#[test]
fn one_period_past_the_limit_is_counted() {
    let periods: Vec<(String, String, String)> = (0..=MAX_PERIOD_WARNINGS)
        .map(|i| {
            (
                format!("p{i}"),
                "2024-05-01".to_string(),
                "2024-04-01".to_string(),
            )
        })
        .collect();
    let scene = render(
        CalendarPlot::new()
            .with_events(["2024-02-01"])
            .with_periods(periods),
    );
    let msgs = skipped(&scene);
    assert_eq!(msgs.len(), MAX_PERIOD_WARNINGS + 1);
    assert!(
        msgs[MAX_PERIOD_WARNINGS].starts_with("1 more period with"),
        "{}",
        msgs[MAX_PERIOD_WARNINGS]
    );

    // Exactly at the limit, every period is named and there is no count.
    let periods: Vec<(String, String, String)> = (0..MAX_PERIOD_WARNINGS)
        .map(|i| {
            (
                format!("p{i}"),
                "2024-05-01".to_string(),
                "2024-04-01".to_string(),
            )
        })
        .collect();
    let scene = render(
        CalendarPlot::new()
            .with_events(["2024-02-01"])
            .with_periods(periods),
    );
    let msgs = skipped(&scene);
    assert_eq!(msgs.len(), MAX_PERIOD_WARNINGS);
    assert!(msgs
        .iter()
        .all(|m| m.contains("not drawn") && m.contains("'p")));
}

fn too_many_days(scene: &Scene) -> Vec<&str> {
    scene
        .warnings
        .iter()
        .filter(|w| w.code == "calendar.too_many_days")
        .map(|w| w.message.as_str())
        .collect()
}

/// Finding 01QR9UKp: a period drew one cell per day with no limit, so two
/// date strings could ask for about 4 million cells. 1900-01-01 to
/// 2000-03-16 is exactly `MAX_CALENDAR_DAYS` days; one day more is cut back
/// to it, and so is a period over all of years 1 to 9999.
#[test]
fn a_period_over_the_day_limit_is_cut_with_a_warning() {
    const { assert!(MAX_CALENDAR_DAYS == 36_600) };
    let range = |end: &str| {
        CalendarPlot::new()
            .with_events(["1950-06-01"])
            .with_date_range("1900-01-01", end)
    };
    assert!(range("2000-03-16").check_periods().is_ok());
    let err = range("2000-03-17").check_periods().unwrap_err();
    assert!(
        err.contains("cover 36601 days, over the limit of 36600"),
        "{err}"
    );
    let at = render(range("2000-03-16"));
    let over = render(range("2000-03-17"));
    let all = render(
        CalendarPlot::new()
            .with_events(["1950-06-01"])
            .with_date_range("1900-01-01", "9999-12-31"),
    );
    assert!(too_many_days(&at).is_empty(), "{:?}", at.warnings);
    for s in [&over, &all] {
        assert_eq!(s.elements.len(), at.elements.len());
        assert_eq!((s.width, s.height), (at.width, at.height));
        let w = too_many_days(s);
        assert_eq!(w.len(), 1, "{:?}", s.warnings);
        assert!(w[0].ends_with("the first 36600 days are drawn"), "{}", w[0]);
    }
}

/// Finding 01QR9UKp: with no period set, every distinct year in the data
/// became a full row. Data in each of years 1 to 9999 is drawn as the first
/// 36,600 days (years 1 to 101, the last one cut short).
#[test]
fn data_in_thousands_of_years_is_cut_to_the_day_limit() {
    let plot = CalendarPlot::new().with_data((1..=9999).map(|y| (format!("{y:04}-01-10"), 1.0)));
    let err = plot.check_periods().unwrap_err();
    assert!(err.contains("over the limit of 36600"), "{err}");
    let scene = render(plot);
    assert_eq!(too_many_days(&scene).len(), 1, "{:?}", scene.warnings);
    // About three elements per day, plus labels: far from 3.65 million days.
    assert!(
        scene.elements.len() < 4 * MAX_CALENDAR_DAYS as usize,
        "{}",
        scene.elements.len()
    );
    // 101 rows, not 9,999: the canvas height follows the periods drawn.
    let hundred =
        render(CalendarPlot::new().with_data((1..=101).map(|y| (format!("{y:04}-01-10"), 1.0))));
    assert_eq!(scene.height, hundred.height);
}

/// The CLI refuses data that would need more days than a calendar draws.
#[test]
fn cli_rejects_data_over_the_day_limit() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut child = Command::new(env!("CARGO_BIN_EXE_kuva"))
        .arg("calendar")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn kuva");
    let mut input = b"date\tvalue\n".to_vec();
    for y in 1800..2000 {
        input.extend(format!("{y}-03-01\t1\n").bytes());
    }
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "stderr: {stderr}");
    assert!(
        stderr.contains("over the limit of 36600"),
        "stderr: {stderr}"
    );
    assert!(out.stdout.is_empty());
}
