use clap::Args;

use kuva::plot::ViolinPlot;
use kuva::render::layout::Layout;
use kuva::render::palette::Palette;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

use crate::data::{ColSpec, DataTable, InputArgs};
use crate::layout_args::{
    apply_axis_args, apply_base_args, apply_signif_args, AxisArgs, BaseArgs, SignifArgs,
};
use crate::output::write_output;

/// Violin plot grouped by a column.
#[derive(Args, Debug)]
pub struct ViolinArgs {
    /// Group column (0-based index or header name; default: 0).
    #[arg(long)]
    pub group_col: Option<ColSpec>,

    /// Value column (0-based index or header name; default: 1).
    #[arg(long)]
    pub value_col: Option<ColSpec>,

    /// Value column(s). Comma-separated for multi-column mode: `--y A,B,C` treats each
    /// column as a separate group (column name = group label). Overrides --value-col.
    #[arg(long, value_delimiter = ',')]
    pub y: Vec<ColSpec>,

    /// Violin fill color (CSS string; default: "steelblue").
    #[arg(long)]
    pub color: Option<String>,

    /// Per-group fill colors (comma-separated CSS colors, e.g. "steelblue,tomato,seagreen").
    /// Colors are matched to groups in the order they appear in the data.
    #[arg(long, value_delimiter = ',')]
    pub group_colors: Option<Vec<String>>,

    /// KDE bandwidth (Silverman's rule-of-thumb if omitted).
    #[arg(long, value_parser = crate::data::parse_bandwidth, allow_hyphen_values = true)]
    pub bandwidth: Option<f64>,

    /// Overlay individual data points as a jittered strip.
    #[arg(long)]
    pub overlay_points: bool,

    /// Overlay individual data points as a non-overlapping beeswarm.
    #[arg(long)]
    pub overlay_swarm: bool,

    /// Render groups on the Y-axis and values on the X-axis.
    #[arg(long)]
    pub horizontal: bool,

    /// Draw lines across each violin at these quantiles, e.g. 0.25,0.5,0.75.
    #[arg(long, value_delimiter = ',', value_parser = parse_quantile, allow_hyphen_values = true)]
    pub quantiles: Option<Vec<f64>>,

    #[command(flatten)]
    pub input: InputArgs,

    #[command(flatten)]
    pub base: BaseArgs,
    #[command(flatten)]
    pub axis: AxisArgs,
    #[command(flatten)]
    pub signif: SignifArgs,
}

/// Clap value parser for one `--quantiles` entry: a number from 0 to 1.
fn parse_quantile(s: &str) -> Result<f64, String> {
    match s.trim().parse::<f64>() {
        Ok(q) if (0.0..=1.0).contains(&q) => Ok(q),
        _ => Err(format!("'{s}' is not a quantile from 0 to 1")),
    }
}

pub fn run(args: ViolinArgs) -> Result<(), String> {
    let color = args
        .color
        .clone()
        .unwrap_or_else(|| "steelblue".to_string());

    // Multi-column --y mode: each column is a group
    if args.y.len() > 1 || args.y.iter().any(|c| c.is_multi()) {
        let table = DataTable::parse(
            args.input.input.as_deref(),
            args.input.header_mode(),
            args.input.delimiter,
            &args.y,
        )?;
        // Expand column ranges / globs against the parsed table (issue #109).
        let cols = table.expand_columns(&args.y)?;
        let mut plot = ViolinPlot::new().with_color(&color);
        if let Some(bw) = args.bandwidth {
            plot = plot.with_bandwidth(bw);
        }
        for col in &cols {
            let name = table.col_display_name(col);
            let values = table.col_f64(col)?;
            plot = plot.with_group(name, values);
        }
        if let Some(colors) = args.group_colors {
            plot = plot.with_group_colors(colors);
        } else {
            let pal = Palette::category10();
            let colors: Vec<String> = (0..cols.len()).map(|i| pal[i].to_string()).collect();
            plot = plot.with_group_colors(colors);
        }
        if args.overlay_swarm {
            plot = plot.with_swarm_overlay();
        } else if args.overlay_points {
            plot = plot.with_strip(0.3);
        }
        if let Some(ref q) = args.quantiles {
            plot = plot.with_quantiles(q.iter().copied());
        }
        if args.horizontal {
            plot = plot.with_horizontal(true);
        }

        #[cfg(feature = "emit_code")]
        if args.base.emit_code {
            print!(
                "{}",
                crate::emit_code::assemble_with_signif(
                    &["kuva::plot::ViolinPlot"],
                    "Violin",
                    &[crate::emit_code::emit_violin_plot(&plot)],
                    &args.base,
                    Some(&args.axis),
                    None,
                    &args.signif,
                    &crate::emit_code::signif_groups(Plot::Violin(plot)),
                )?
            );
            return Ok(());
        }

        let plots = vec![Plot::Violin(plot)];
        let layout = Layout::auto_from_plots(&plots);
        let layout = apply_base_args(layout, &args.base);
        let layout = apply_axis_args(layout, &args.axis);
        let layout = apply_signif_args(layout, &args.signif)?;
        let scene = render_multiple(plots, layout);
        return write_output(scene, &args.base);
    }

    let value_col = if args.y.len() == 1 {
        args.y[0].clone()
    } else {
        args.value_col.unwrap_or(ColSpec::Index(1))
    };
    let proj: Vec<ColSpec> = vec![
        args.group_col.clone().unwrap_or(ColSpec::Index(0)),
        value_col.clone(),
    ];
    let table = DataTable::parse(
        args.input.input.as_deref(),
        args.input.header_mode(),
        args.input.delimiter,
        &proj,
    )?;

    let group_col = args.group_col.unwrap_or(ColSpec::Index(0));
    let groups = table.group_by(&group_col)?;

    let mut plot = ViolinPlot::new().with_color(&color);

    if let Some(bw) = args.bandwidth {
        plot = plot.with_bandwidth(bw);
    }

    for (name, subtable) in groups {
        let values = subtable.col_f64(&value_col)?;
        plot = plot.with_group(name, values);
    }

    if let Some(colors) = args.group_colors {
        plot = plot.with_group_colors(colors);
    }

    if args.overlay_swarm {
        plot = plot.with_swarm_overlay();
    } else if args.overlay_points {
        plot = plot.with_strip(0.3);
    }

    if let Some(ref q) = args.quantiles {
        plot = plot.with_quantiles(q.iter().copied());
    }
    if args.horizontal {
        plot = plot.with_horizontal(true);
    }

    #[cfg(feature = "emit_code")]
    if args.base.emit_code {
        print!(
            "{}",
            crate::emit_code::assemble_with_signif(
                &["kuva::plot::ViolinPlot"],
                "Violin",
                &[crate::emit_code::emit_violin_plot(&plot)],
                &args.base,
                Some(&args.axis),
                None,
                &args.signif,
                &crate::emit_code::signif_groups(Plot::Violin(plot)),
            )?
        );
        return Ok(());
    }

    let plots = vec![Plot::Violin(plot)];
    let layout = Layout::auto_from_plots(&plots);
    let layout = apply_base_args(layout, &args.base);
    let layout = apply_axis_args(layout, &args.axis);
    let layout = apply_signif_args(layout, &args.signif)?;
    let scene = render_multiple(plots, layout);
    write_output(scene, &args.base)
}
