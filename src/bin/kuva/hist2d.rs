use clap::Args;

use kuva::plot::histogram2d::Histogram2D;
use kuva::render::layout::{Layout, TickFormat};
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

use crate::data::{ColSpec, DataTable, InputArgs};
use crate::layout_args::{
    apply_axis_args, apply_base_args, apply_log_args, AxisArgs, BaseArgs, LogArgs,
};
use crate::output::write_output;

/// 2-D density histogram from two numeric columns.
#[derive(Args, Debug)]
pub struct Hist2dArgs {
    /// X-axis column (0-based index or header name; default: 0).
    #[arg(long)]
    pub x: Option<ColSpec>,

    /// Y-axis column (0-based index or header name; default: 1).
    #[arg(long)]
    pub y: Option<ColSpec>,

    /// Number of bins on the X axis (default: 10). `--bins-x` times `--bins-y`
    /// may be at most 1,000,000.
    #[arg(long, default_value_t = 10,
          value_parser = crate::layout_args::count_in::<1, { kuva::plot::histogram2d::MAX_CELLS }>)]
    pub bins_x: usize,

    /// Number of bins on the Y axis (default: 10).
    #[arg(long, default_value_t = 10,
          value_parser = crate::layout_args::count_in::<1, { kuva::plot::histogram2d::MAX_CELLS }>)]
    pub bins_y: usize,

    /// Color map (default: viridis). Run `kuva hist2d --help` for accepted names.
    #[arg(long, default_value = "viridis")]
    pub colormap: String,

    /// Overlay the Pearson correlation coefficient.
    #[arg(long)]
    pub correlation: bool,

    /// Log-scale the color mapping (log10(count+1)). Useful when a few high-density
    /// bins dominate the color scale and obscure structure elsewhere.
    #[arg(long)]
    pub log_count: bool,

    /// Colorbar tick label format: auto (default), sci, integer, fixed2.
    /// auto: integers as-is, scientific notation for counts ≥ 10 000.
    /// sci: always scientific notation. integer: round to nearest integer.
    /// fixed2: two decimal places.
    #[arg(long, default_value = "auto")]
    pub colorbar_tick_format: String,

    #[command(flatten)]
    pub input: InputArgs,

    #[command(flatten)]
    pub base: BaseArgs,
    #[command(flatten)]
    pub axis: AxisArgs,
    #[command(flatten)]
    pub log: LogArgs,
}

fn parse_colorbar_tick_format(name: &str) -> TickFormat {
    match name {
        "sci" => TickFormat::Sci,
        "integer" => TickFormat::Integer,
        "fixed2" => TickFormat::Fixed(2),
        _ => TickFormat::Auto,
    }
}

use crate::data::parse_colormap;

pub fn run(args: Hist2dArgs) -> Result<(), String> {
    use kuva::plot::histogram2d::MAX_CELLS;
    if args
        .bins_x
        .checked_mul(args.bins_y)
        .is_none_or(|n| n > MAX_CELLS)
    {
        return Err(format!(
            "--bins-x {} by --bins-y {} is over the {MAX_CELLS} bin limit",
            args.bins_x, args.bins_y
        ));
    }
    let proj: Vec<ColSpec> = vec![
        args.x.clone().unwrap_or(ColSpec::Index(0)),
        args.y.clone().unwrap_or(ColSpec::Index(1)),
    ];
    let table = DataTable::parse(
        args.input.input.as_deref(),
        args.input.header_mode(),
        args.input.delimiter,
        &proj,
    )?;

    let x_col = args.x.unwrap_or(ColSpec::Index(0));
    let y_col = args.y.unwrap_or(ColSpec::Index(1));

    let xs = table.col_f64(&x_col)?;
    let ys = table.col_f64(&y_col)?;

    let data: Vec<(f64, f64)> = xs.into_iter().zip(ys).collect();

    if data.is_empty() {
        return Err("hist2d input has no data".into());
    }

    // Use --x-min/--x-max/--y-min/--y-max to control the binning range when
    // provided. This is critical for real data with outliers: without explicit
    // bounds the range spans data_min..data_max and sparse outliers create a
    // wide grid where most bins are empty.
    let x_min = args
        .axis
        .x_min
        .unwrap_or_else(|| data.iter().map(|p| p.0).fold(f64::INFINITY, f64::min));
    let x_max = args
        .axis
        .x_max
        .unwrap_or_else(|| data.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max));
    let y_min = args
        .axis
        .y_min
        .unwrap_or_else(|| data.iter().map(|p| p.1).fold(f64::INFINITY, f64::min));
    let y_max = args
        .axis
        .y_max
        .unwrap_or_else(|| data.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max));

    let mut plot = Histogram2D::new()
        .with_data(
            data,
            (x_min, x_max),
            (y_min, y_max),
            args.bins_x,
            args.bins_y,
        )
        .with_color_map(parse_colormap(&args.colormap));

    if args.correlation {
        plot = plot.with_correlation();
    }
    if args.log_count {
        plot = plot.with_log_count();
    }

    #[cfg(feature = "emit_code")]
    if args.base.emit_code {
        print!(
            "{}",
            crate::emit_code::assemble(
                &["kuva::plot::Histogram2D", "kuva::plot::ColorMap"],
                "Histogram2d",
                &[crate::emit_code::emit_histogram2d_plot(&plot)],
                &args.base,
                Some(&args.axis),
                Some(&args.log),
            )
        );
        return Ok(());
    }

    let plots = vec![Plot::Histogram2d(plot)];
    let layout = Layout::auto_from_plots(&plots);
    let layout = apply_base_args(layout, &args.base);
    let layout = apply_axis_args(layout, &args.axis);
    let layout = apply_log_args(layout, &args.log);
    let layout =
        layout.with_colorbar_tick_format(parse_colorbar_tick_format(&args.colorbar_tick_format));
    let scene = render_multiple(plots, layout);
    write_output(scene, &args.base)
}
