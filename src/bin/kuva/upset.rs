use clap::Args;
use std::collections::BTreeMap;

use kuva::plot::{UpSetPlot, UpSetSort};
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

use crate::data::{DataTable, InputArgs};
use crate::layout_args::{apply_base_args, BaseArgs};
use crate::output::write_output;

/// UpSet intersection plot from binary set-membership columns.
#[derive(Args, Debug)]
pub struct UpSetArgs {
    /// Sort intersections: frequency (default), degree, natural.
    #[arg(long, default_value = "frequency")]
    pub sort: String,

    /// Show only this many intersections (largest first).
    #[arg(long)]
    pub max_visible: Option<usize>,

    #[command(flatten)]
    pub input: InputArgs,

    #[command(flatten)]
    pub base: BaseArgs,
}

pub fn run(args: UpSetArgs) -> Result<(), String> {
    if args.base.terminal {
        eprintln_safe!("UpSet plots are not yet supported in terminal mode.");
        return Ok(());
    }

    let table = DataTable::parse(
        args.input.input.as_deref(),
        args.input.header_mode(),
        args.input.delimiter,
        &[],
    )?;

    if table.rows.is_empty() {
        return Err("upset input has no data rows".into());
    }
    let ncols = table.rows[0].len();
    // Intersections are u64 bitmasks, so a 65th column has no bit of its own and
    // would wrap onto the first. Say so rather than drawing a quietly wrong plot.
    if ncols > UpSetPlot::MAX_SETS {
        return Err(format!(
            "upset supports at most {} sets, but the input has {ncols} columns",
            UpSetPlot::MAX_SETS
        ));
    }

    // Set names from header or generate defaults.
    let set_names: Vec<String> = if let Some(ref hdr) = table.header {
        hdr.to_vec()
    } else {
        (0..ncols).map(|i| format!("Set_{i}")).collect()
    };

    // Group rows by bitmask to compute intersection sizes.
    let mut mask_counts: BTreeMap<u64, usize> = BTreeMap::new();
    for row in &table.rows {
        let mut mask: u64 = 0;
        for (i, cell) in row.iter().enumerate().take(ncols) {
            if cell.trim().parse::<f64>().map(|x| x > 0.5).unwrap_or(false) {
                mask |= 1u64 << i;
            }
        }
        if mask > 0 {
            *mask_counts.entry(mask).or_default() += 1;
        }
    }

    // Per-set sizes: count of 1s in each column.
    let set_sizes: Vec<usize> = (0..ncols)
        .map(|i| {
            mask_counts
                .iter()
                .filter(|(mask, _)| *mask & (1u64 << i) != 0)
                .map(|(_, count)| count)
                .sum()
        })
        .collect();

    let intersections: Vec<(u64, usize)> = mask_counts.into_iter().collect();

    let sort = match args.sort.as_str() {
        "degree" => UpSetSort::ByDegree,
        "natural" => UpSetSort::Natural,
        _ => UpSetSort::ByFrequency,
    };

    let mut plot = UpSetPlot::new()
        .with_data(set_names, set_sizes, intersections)
        .with_sort(sort);

    if let Some(n) = args.max_visible {
        plot = plot.with_max_visible(n);
    }

    #[cfg(feature = "emit_code")]
    if args.base.emit_code {
        print!(
            "{}",
            crate::emit_code::assemble(
                &["kuva::plot::UpSetPlot", "kuva::plot::UpSetSort"],
                "UpSet",
                &[crate::emit_code::emit_upset_plot(&plot)],
                &args.base,
                None,
                None,
            )
        );
        return Ok(());
    }

    let plots = vec![Plot::UpSet(plot)];
    let layout = Layout::auto_from_plots(&plots);
    let layout = apply_base_args(layout, &args.base);
    let scene = render_multiple(plots, layout);
    write_output(scene, &args.base)
}
