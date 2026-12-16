use crate::plot::MAX_COUNT_OPTION;
use std::sync::Arc;

use crate::plot::bar::BarPlot;
use crate::plot::boxplot::BoxPlot;
use crate::plot::brick::BrickPlot;
use crate::plot::histogram::Histogram;
use crate::plot::line::LinePlot;
use crate::plot::logo::SequenceLogo;
use crate::plot::scatter::{ScatterPlot, TrendLine};
use crate::plot::violin::ViolinPlot;

use crate::plot::band::BandPlot;
use crate::plot::bump::BumpPlot;
use crate::plot::calendar::CalendarPlot;
use crate::plot::candlestick::CandlestickPlot;
use crate::plot::chord::ChordPlot;
use crate::plot::clustermap::Clustermap;
use crate::plot::contour::ContourPlot;
use crate::plot::density::DensityPlot;
use crate::plot::diceplot::DicePlot;
use crate::plot::dotplot::DotPlot;
use crate::plot::ecdf::EcdfPlot;
use crate::plot::forest::ForestPlot;
use crate::plot::funnel::FunnelPlot;
use crate::plot::gantt::GanttPlot;
use crate::plot::hexbin::HexbinPlot;
use crate::plot::horizon::HorizonPlot;
use crate::plot::jointplot::JointPlot;
use crate::plot::legend::ColorBarInfo;
use crate::plot::legend_plot::LegendPlot;
use crate::plot::lollipop::LollipopPlot;
use crate::plot::manhattan::ManhattanPlot;
use crate::plot::mosaic::MosaicPlot;
use crate::plot::network::NetworkPlot;
use crate::plot::parallel::ParallelPlot;
use crate::plot::pareto::ParetoPlot;
use crate::plot::phylo::PhyloTree;
use crate::plot::polar::PolarPlot;
use crate::plot::pr::PrPlot;
use crate::plot::pyramid::PopulationPyramid;
use crate::plot::qq::QQPlot;
use crate::plot::quiver::QuiverPlot;
use crate::plot::quiver3d::Quiver3DPlot;
use crate::plot::radar::RadarPlot;
use crate::plot::raincloud::RaincloudPlot;
use crate::plot::ridgeline::RidgelinePlot;
use crate::plot::roc::RocPlot;
use crate::plot::rose::RosePlot;
use crate::plot::sankey::SankeyPlot;
use crate::plot::scatter3d::Scatter3DPlot;
use crate::plot::slope::SlopePlot;
use crate::plot::stacked_area::StackedAreaPlot;
use crate::plot::streamgraph::StreamgraphPlot;
use crate::plot::strip::StripPlot;
use crate::plot::sunburst::SunburstPlot;
use crate::plot::surface3d::Surface3DPlot;
use crate::plot::survival::SurvivalPlot;
use crate::plot::synteny::SyntenyPlot;
use crate::plot::ternary::TernaryPlot;
use crate::plot::text::TextPlot;
use crate::plot::treemap::TreemapPlot;
use crate::plot::upset::UpSetPlot;
use crate::plot::venn::VennPlot;
use crate::plot::volcano::VolcanoPlot;
use crate::plot::waffle::WafflePlot;
use crate::plot::waterfall::{WaterfallKind, WaterfallPlot};
use crate::plot::{Heatmap, Histogram2D, PiePlot, SeriesPlot};
use crate::render::render_utils;

pub enum Plot {
    Scatter(ScatterPlot),
    Line(LinePlot),
    Bar(BarPlot),
    Histogram(Histogram),
    Histogram2d(Histogram2D),
    Box(BoxPlot),
    Violin(ViolinPlot),
    Series(SeriesPlot),
    Pie(PiePlot),
    Heatmap(Heatmap),
    Brick(BrickPlot),
    Band(BandPlot),
    Waterfall(WaterfallPlot),
    Strip(StripPlot),
    Volcano(VolcanoPlot),
    Manhattan(ManhattanPlot),
    DotPlot(DotPlot),
    UpSet(UpSetPlot),
    StackedArea(StackedAreaPlot),
    Candlestick(CandlestickPlot),
    Contour(ContourPlot),
    Chord(ChordPlot),
    Sankey(SankeyPlot),
    PhyloTree(PhyloTree),
    Synteny(SyntenyPlot),
    Density(DensityPlot),
    Ridgeline(RidgelinePlot),
    Polar(PolarPlot),
    Ternary(TernaryPlot),
    DicePlot(DicePlot),
    Forest(ForestPlot),
    Scatter3D(Scatter3DPlot),
    Surface3D(Surface3DPlot),
    Clustermap(Clustermap),
    Joint(JointPlot),
    Raincloud(RaincloudPlot),
    Lollipop(LollipopPlot),
    Survival(SurvivalPlot),
    Roc(RocPlot),
    Pr(PrPlot),
    Slope(SlopePlot),
    Venn(VennPlot),
    Parallel(ParallelPlot),
    Pareto(ParetoPlot),
    Mosaic(MosaicPlot),
    Ecdf(EcdfPlot),
    QQ(QQPlot),
    Network(NetworkPlot),
    Streamgraph(StreamgraphPlot),
    Radar(RadarPlot),
    Hexbin(HexbinPlot),
    Treemap(TreemapPlot),
    Sunburst(SunburstPlot),
    Bump(BumpPlot),
    Funnel(FunnelPlot),
    Rose(RosePlot),
    Calendar(CalendarPlot),
    Pyramid(PopulationPyramid),
    Waffle(WafflePlot),
    Horizon(HorizonPlot),
    Gantt(GanttPlot),
    Text(TextPlot),
    LegendPlot(LegendPlot),
    Quiver(QuiverPlot),
    SequenceLogo(SequenceLogo),
    Quiver3D(Quiver3DPlot),
}

impl From<ScatterPlot> for Plot {
    fn from(p: ScatterPlot) -> Self {
        Plot::Scatter(p)
    }
}
impl From<LinePlot> for Plot {
    fn from(p: LinePlot) -> Self {
        Plot::Line(p)
    }
}
impl From<BarPlot> for Plot {
    fn from(p: BarPlot) -> Self {
        Plot::Bar(p)
    }
}
impl From<Histogram> for Plot {
    fn from(p: Histogram) -> Self {
        Plot::Histogram(p)
    }
}
impl From<Histogram2D> for Plot {
    fn from(p: Histogram2D) -> Self {
        Plot::Histogram2d(p)
    }
}
impl From<BoxPlot> for Plot {
    fn from(p: BoxPlot) -> Self {
        Plot::Box(p)
    }
}
impl From<ViolinPlot> for Plot {
    fn from(p: ViolinPlot) -> Self {
        Plot::Violin(p)
    }
}
impl From<SeriesPlot> for Plot {
    fn from(p: SeriesPlot) -> Self {
        Plot::Series(p)
    }
}
impl From<PiePlot> for Plot {
    fn from(p: PiePlot) -> Self {
        Plot::Pie(p)
    }
}
impl From<Heatmap> for Plot {
    fn from(p: Heatmap) -> Self {
        Plot::Heatmap(p)
    }
}
impl From<BrickPlot> for Plot {
    fn from(p: BrickPlot) -> Self {
        Plot::Brick(p)
    }
}
impl From<BandPlot> for Plot {
    fn from(p: BandPlot) -> Self {
        Plot::Band(p)
    }
}
impl From<WaterfallPlot> for Plot {
    fn from(p: WaterfallPlot) -> Self {
        Plot::Waterfall(p)
    }
}
impl From<StripPlot> for Plot {
    fn from(p: StripPlot) -> Self {
        Plot::Strip(p)
    }
}
impl From<VolcanoPlot> for Plot {
    fn from(p: VolcanoPlot) -> Self {
        Plot::Volcano(p)
    }
}
impl From<ManhattanPlot> for Plot {
    fn from(p: ManhattanPlot) -> Self {
        Plot::Manhattan(p)
    }
}
impl From<DotPlot> for Plot {
    fn from(p: DotPlot) -> Self {
        Plot::DotPlot(p)
    }
}
impl From<UpSetPlot> for Plot {
    fn from(p: UpSetPlot) -> Self {
        Plot::UpSet(p)
    }
}
impl From<StackedAreaPlot> for Plot {
    fn from(p: StackedAreaPlot) -> Self {
        Plot::StackedArea(p)
    }
}
impl From<CandlestickPlot> for Plot {
    fn from(p: CandlestickPlot) -> Self {
        Plot::Candlestick(p)
    }
}
impl From<ContourPlot> for Plot {
    fn from(p: ContourPlot) -> Self {
        Plot::Contour(p)
    }
}
impl From<ChordPlot> for Plot {
    fn from(p: ChordPlot) -> Self {
        Plot::Chord(p)
    }
}
impl From<SankeyPlot> for Plot {
    fn from(p: SankeyPlot) -> Self {
        Plot::Sankey(p)
    }
}
impl From<PhyloTree> for Plot {
    fn from(p: PhyloTree) -> Self {
        Plot::PhyloTree(p)
    }
}
impl From<SyntenyPlot> for Plot {
    fn from(p: SyntenyPlot) -> Self {
        Plot::Synteny(p)
    }
}
impl From<DensityPlot> for Plot {
    fn from(p: DensityPlot) -> Self {
        Plot::Density(p)
    }
}
impl From<RidgelinePlot> for Plot {
    fn from(p: RidgelinePlot) -> Self {
        Plot::Ridgeline(p)
    }
}
impl From<PolarPlot> for Plot {
    fn from(p: PolarPlot) -> Self {
        Plot::Polar(p)
    }
}
impl From<TernaryPlot> for Plot {
    fn from(p: TernaryPlot) -> Self {
        Plot::Ternary(p)
    }
}
impl From<DicePlot> for Plot {
    fn from(p: DicePlot) -> Self {
        Plot::DicePlot(p)
    }
}
impl From<ForestPlot> for Plot {
    fn from(p: ForestPlot) -> Self {
        Plot::Forest(p)
    }
}
impl From<Scatter3DPlot> for Plot {
    fn from(p: Scatter3DPlot) -> Self {
        Plot::Scatter3D(p)
    }
}
impl From<Surface3DPlot> for Plot {
    fn from(p: Surface3DPlot) -> Self {
        Plot::Surface3D(p)
    }
}
impl From<Clustermap> for Plot {
    fn from(p: Clustermap) -> Self {
        Plot::Clustermap(p)
    }
}
impl From<JointPlot> for Plot {
    fn from(p: JointPlot) -> Self {
        Plot::Joint(p)
    }
}
impl From<RaincloudPlot> for Plot {
    fn from(p: RaincloudPlot) -> Self {
        Plot::Raincloud(p)
    }
}
impl From<LollipopPlot> for Plot {
    fn from(p: LollipopPlot) -> Self {
        Plot::Lollipop(p)
    }
}
impl From<SurvivalPlot> for Plot {
    fn from(p: SurvivalPlot) -> Self {
        Plot::Survival(p)
    }
}
impl From<RocPlot> for Plot {
    fn from(p: RocPlot) -> Self {
        Plot::Roc(p)
    }
}
impl From<PrPlot> for Plot {
    fn from(p: PrPlot) -> Self {
        Plot::Pr(p)
    }
}
impl From<SlopePlot> for Plot {
    fn from(p: SlopePlot) -> Self {
        Plot::Slope(p)
    }
}
impl From<VennPlot> for Plot {
    fn from(p: VennPlot) -> Self {
        Plot::Venn(p)
    }
}
impl From<ParallelPlot> for Plot {
    fn from(p: ParallelPlot) -> Self {
        Plot::Parallel(p)
    }
}
impl From<ParetoPlot> for Plot {
    fn from(p: ParetoPlot) -> Self {
        Plot::Pareto(p)
    }
}
impl From<MosaicPlot> for Plot {
    fn from(p: MosaicPlot) -> Self {
        Plot::Mosaic(p)
    }
}
impl From<EcdfPlot> for Plot {
    fn from(p: EcdfPlot) -> Self {
        Plot::Ecdf(p)
    }
}
impl From<QQPlot> for Plot {
    fn from(p: QQPlot) -> Self {
        Plot::QQ(p)
    }
}
impl From<NetworkPlot> for Plot {
    fn from(p: NetworkPlot) -> Self {
        Plot::Network(p)
    }
}
impl From<StreamgraphPlot> for Plot {
    fn from(p: StreamgraphPlot) -> Self {
        Plot::Streamgraph(p)
    }
}
impl From<RadarPlot> for Plot {
    fn from(p: RadarPlot) -> Self {
        Plot::Radar(p)
    }
}
impl From<HexbinPlot> for Plot {
    fn from(p: HexbinPlot) -> Self {
        Plot::Hexbin(p)
    }
}
impl From<TreemapPlot> for Plot {
    fn from(p: TreemapPlot) -> Self {
        Plot::Treemap(p)
    }
}
impl From<SunburstPlot> for Plot {
    fn from(p: SunburstPlot) -> Self {
        Plot::Sunburst(p)
    }
}
impl From<BumpPlot> for Plot {
    fn from(p: BumpPlot) -> Self {
        Plot::Bump(p)
    }
}
impl From<FunnelPlot> for Plot {
    fn from(p: FunnelPlot) -> Self {
        Plot::Funnel(p)
    }
}
impl From<RosePlot> for Plot {
    fn from(p: RosePlot) -> Self {
        Plot::Rose(p)
    }
}
impl From<CalendarPlot> for Plot {
    fn from(p: CalendarPlot) -> Self {
        Plot::Calendar(p)
    }
}
impl From<PopulationPyramid> for Plot {
    fn from(p: PopulationPyramid) -> Self {
        Plot::Pyramid(p)
    }
}
impl From<WafflePlot> for Plot {
    fn from(p: WafflePlot) -> Self {
        Plot::Waffle(p)
    }
}
impl From<HorizonPlot> for Plot {
    fn from(p: HorizonPlot) -> Self {
        Plot::Horizon(p)
    }
}
impl From<GanttPlot> for Plot {
    fn from(p: GanttPlot) -> Self {
        Plot::Gantt(p)
    }
}
impl From<TextPlot> for Plot {
    fn from(p: TextPlot) -> Self {
        Plot::Text(p)
    }
}
impl From<LegendPlot> for Plot {
    fn from(p: LegendPlot) -> Self {
        Plot::LegendPlot(p)
    }
}
impl From<QuiverPlot> for Plot {
    fn from(p: QuiverPlot) -> Self {
        Plot::Quiver(p)
    }
}
impl From<Quiver3DPlot> for Plot {
    fn from(p: Quiver3DPlot) -> Self {
        Plot::Quiver3D(p)
    }
}

impl From<SequenceLogo> for Plot {
    fn from(p: SequenceLogo) -> Self {
        Plot::SequenceLogo(p)
    }
}

use crate::plot::colormap::ColorMap;
use crate::plot::plot3d::DataRanges3D;

fn colorbar_from_z(
    cmap: &ColorMap,
    ranges: DataRanges3D,
    label: Option<String>,
) -> Option<ColorBarInfo> {
    let (z_min, z_max) = ranges.z;
    if !z_min.is_finite() || !z_max.is_finite() {
        return None;
    }
    colorbar_linear(cmap, z_min, z_max, label)
}

/// Standard linearly-normalized colorbar: `map_fn(t) = cmap((t - min) / (max - min))`,
/// clamped to `[0, 1]`. Used by every continuous-colormap plot.
pub(crate) fn colorbar_linear(
    cmap: &ColorMap,
    min: f64,
    max: f64,
    label: Option<String>,
) -> Option<ColorBarInfo> {
    if !min.is_finite() || !max.is_finite() {
        return None;
    }
    let cmap = cmap.clone();
    let span = max - min;
    Some(ColorBarInfo {
        map_fn: Arc::new(move |t| {
            let norm = if !span.is_finite() || span <= 0.0 {
                0.0
            } else {
                ((t - min) / span).clamp(0.0, 1.0)
            };
            cmap.map(norm)
        }),
        min_value: min,
        max_value: max,
        label,
        tick_labels: None,
        tick_values: None,
    })
}

fn bounds_from_2d<I>(points: I) -> Option<((f64, f64), (f64, f64))>
where
    I: IntoIterator,
    I::Item: Into<(f64, f64)>,
{
    let mut iter = points.into_iter().map(Into::into);
    let (x0, y0) = iter.next()?;
    let (mut x_min, mut x_max) = (x0, x0);
    let (mut y_min, mut y_max) = (y0, y0);
    for (x, y) in iter {
        x_min = x_min.min(x);
        x_max = x_max.max(x);
        y_min = y_min.min(y);
        y_max = y_max.max(y);
    }
    Some(((x_min, x_max), (y_min, y_max)))
}

fn _bounds_from_1d(points: &[f64]) -> Option<((f64, f64), (f64, f64))> {
    if points.is_empty() {
        return None;
    }
    let (mut min_val, mut max_val) = (points[0], points[0]);
    for i in points {
        min_val = min_val.min(*i);
        max_val = max_val.max(*i);
    }

    Some(((0.0f64, points.len() as f64), (min_val, max_val)))
}

impl Plot {
    /// Set the primary color for single-color plot types.
    /// Multi-element plots (Bar, Pie, Brick) and grid plots (Heatmap, Histogram2d) are skipped.
    pub fn set_color(&mut self, color: &str) {
        match self {
            Plot::Scatter(s) => s.color = color.into(),
            Plot::Line(l) => l.color = color.into(),
            Plot::Series(s) => s.color = color.into(),
            Plot::Histogram(h) => h.color = color.into(),
            Plot::Box(b) => b.color = color.into(),
            Plot::Violin(v) => v.color = color.into(),
            Plot::Band(b) => b.color = color.into(),
            Plot::Strip(s) => s.color = color.into(),
            Plot::Density(d) => d.color = color.into(),
            Plot::Forest(f) => f.color = color.into(),
            Plot::Scatter3D(s) => s.color = color.into(),
            Plot::Surface3D(s) => s.color = color.into(),
            Plot::Raincloud(r) => r.color = color.into(),
            Plot::Lollipop(l) => l.color = color.into(),
            Plot::Survival(s) => s.color = color.into(),
            Plot::Roc(r) => r.color = color.into(),
            Plot::Pr(r) => r.color = color.into(),
            Plot::Slope(s) => s.color = color.into(),
            Plot::Parallel(p) => p.color = color.into(),
            Plot::Ecdf(e) => e.color = color.into(),
            Plot::QQ(q) => q.color = color.into(),
            Plot::Quiver(q) => q.color = color.into(),
            // SequenceLogo colors per-letter via AlphabetPalette — no single primary color.
            Plot::SequenceLogo(_) => {}
            Plot::Quiver3D(q) => q.color = color.into(),
            _ => {} // multi-series plots (StackedArea, Streamgraph, etc.) skip palette auto-assign
        }
    }

    pub fn bounds(&self) -> Option<((f64, f64), (f64, f64))> {
        match self {
            Plot::Scatter(s) => {
                let ((mut x_min, mut x_max), (mut y_min, mut y_max)) = bounds_from_2d(&s.data)?;

                // Expand with error bars
                for point in &s.data {
                    let x_lo = point.x - point.x_err.map_or(0.0, |e| e.0);
                    let x_hi = point.x + point.x_err.map_or(0.0, |e| e.1);
                    let y_lo = point.y - point.y_err.map_or(0.0, |e| e.0);
                    let y_hi = point.y + point.y_err.map_or(0.0, |e| e.1);

                    x_min = x_min.min(x_lo);
                    x_max = x_max.max(x_hi);
                    y_min = y_min.min(y_lo);
                    y_max = y_max.max(y_hi);
                }

                // Expand for band
                if let Some(ref band) = s.band {
                    for &y in &band.y_lower {
                        y_min = y_min.min(y);
                    }
                    for &y in &band.y_upper {
                        y_max = y_max.max(y);
                    }
                }

                // Expand for a linear trend, which extrapolates to the axis edges.
                // The LOESS path is clipped to these bounds; it can also exceed the
                // observed y-range, but is not computed here to expand the axes.
                if let Some(TrendLine::Linear) = s.trend {
                    if let Some(fit) = render_utils::linear_fit(&s.data) {
                        for x in [x_min, x_max] {
                            if let Some(y) = fit.predict(x) {
                                y_min = y_min.min(y);
                                y_max = y_max.max(y);
                            }
                        }
                    }
                }

                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::Line(p) => {
                let ((x_min, x_max), (mut y_min, mut y_max)) = bounds_from_2d(&p.data)?;
                if let Some(ref band) = p.band {
                    for &y in &band.y_lower {
                        y_min = y_min.min(y);
                    }
                    for &y in &band.y_upper {
                        y_max = y_max.max(y);
                    }
                }
                Some(((x_min, x_max), (y_min, y_max)))
            }
            // Plot::Series(s) => bounds_from_1d(&s.values),
            Plot::Series(sp) => {
                if sp.values.is_empty() {
                    None
                } else {
                    let x_min = 0.0;
                    let x_max = sp.values.len() as f64 - 1.0;

                    let mut y_min = f64::INFINITY;
                    let mut y_max = f64::NEG_INFINITY;

                    for &v in &sp.values {
                        y_min = y_min.min(v);
                        y_max = y_max.max(v);
                    }

                    Some(((x_min, x_max), (y_min, y_max)))
                }
            }
            Plot::Bar(bp) => {
                if bp.groups.is_empty() {
                    None
                } else {
                    let cat_min = 0.5;
                    let cat_max = bp.groups.len() as f64 + 0.5;
                    // The value axis always reaches the baseline the bars start
                    // from, or they would start off the plot.
                    let mut data_min: f64 = bp.baseline;
                    let mut data_max = bp.baseline;
                    let mut flat_i = 0usize;
                    if bp.stacked {
                        for group in &bp.groups {
                            let mut accum = bp.baseline;
                            for bar in &group.bars {
                                accum += bar.value;
                                let (lo, hi) = bp
                                    .errors
                                    .as_ref()
                                    .and_then(|e| e.get(flat_i))
                                    .copied()
                                    .unwrap_or((0.0, 0.0));
                                data_max = data_max.max(accum + hi);
                                data_min = data_min.min(accum - lo);
                                flat_i += 1;
                            }
                        }
                    } else {
                        for group in &bp.groups {
                            for bar in &group.bars {
                                let (lo, hi) = bp
                                    .errors
                                    .as_ref()
                                    .and_then(|e| e.get(flat_i))
                                    .copied()
                                    .unwrap_or((0.0, 0.0));
                                data_max = data_max.max(bar.value + hi);
                                data_min = data_min.min(bar.value - lo);
                                flat_i += 1;
                            }
                        }
                    }

                    if bp.horizontal {
                        Some(((data_min, data_max), (cat_min, cat_max)))
                    } else {
                        Some(((cat_min, cat_max), (data_min, data_max)))
                    }
                }
            }
            Plot::Pareto(pp) => {
                if pp.categories.is_empty() {
                    None
                } else {
                    let bars = pp.render_bars();
                    let cat_min = 0.5;
                    let cat_max = bars.len() as f64 + 0.5;
                    let data_max = bars.iter().map(|b| b.value()).fold(0.0_f64, f64::max);
                    if pp.horizontal {
                        Some(((0.0, data_max), (cat_min, cat_max)))
                    } else {
                        Some(((cat_min, cat_max), (0.0, data_max)))
                    }
                }
            }
            Plot::Histogram(h) => {
                // Precomputed path: derive bounds from edges and counts directly
                if let Some((edges, _)) = &h.precomputed {
                    let heights = h.precomputed_heights()?;
                    let x_min = edges[0];
                    let x_max = edges[heights.len()];
                    let max_y = if h.normalize && !h.density {
                        1.0
                    } else {
                        heights.iter().cloned().fold(0.0_f64, f64::max)
                    };
                    return Some(((x_min, x_max), (0.0, max_y)));
                }
                // Auto-binning path: reuse the renderer's shared binning so bounds()
                // agrees on bin count and peak for every mode (step/cumulative/stacked/
                // weighted/bin-method).
                let Some(binned) = h.compute_bins() else {
                    return Some(((0.0, 1.0), (0.0, 1.0)));
                };
                let range = binned.range;
                let mut max_y = binned.max_y;

                // KDE overlay only applies to a single, non-cumulative series (matches the
                // renderer guard); extend the y-extent to fit its peak when present.
                if h.show_kde && h.groups.is_empty() && !h.cumulative && h.data.len() >= 2 {
                    let bw = h
                        .kde_bandwidth
                        .unwrap_or_else(|| render_utils::silverman_bandwidth(&h.data));
                    let n = h.data.len() as f64;
                    let density_norm = 1.0 / (n * bw * (2.0 * std::f64::consts::PI).sqrt());
                    let kde = render_utils::simple_kde(&h.data, bw, h.kde_samples);
                    let peak_density = kde.iter().map(|(_, y)| *y).fold(0.0_f64, f64::max);
                    let kde_peak_height = peak_density * density_norm * h.kde_height_scale(&binned);
                    max_y = max_y.max(kde_peak_height);
                }

                Some((range, (0.0, max_y)))
            }
            Plot::Box(bp) => {
                if bp.groups.is_empty() {
                    None
                } else {
                    let cat_min = 0.5;
                    let cat_max = bp.groups.len() as f64 + 0.5;

                    let mut data_min = f64::INFINITY;
                    let mut data_max = f64::NEG_INFINITY;
                    for g in &bp.groups {
                        let vals = g.sorted_finite();
                        let Some(stats) = render_utils::box_stats(&vals) else {
                            continue;
                        };
                        // What is drawn: the whiskers, plus every value when outliers
                        // or an overlay show the points beyond them.
                        let (lo, hi) = if bp.show_outliers || bp.overlay.is_some() {
                            (vals[0], vals[vals.len() - 1])
                        } else {
                            (stats.low, stats.high)
                        };
                        data_min = data_min.min(lo);
                        data_max = data_max.max(hi);
                        // The mean can lie outside the fences when outliers pull it.
                        if let Some(m) = g.mean().filter(|_| bp.show_mean) {
                            data_min = data_min.min(m);
                            data_max = data_max.max(m);
                        }
                    }
                    if !data_min.is_finite() || !data_max.is_finite() {
                        return None;
                    }

                    if bp.horizontal {
                        Some(((data_min, data_max), (cat_min, cat_max)))
                    } else {
                        Some(((cat_min, cat_max), (data_min, data_max)))
                    }
                }
            }
            Plot::Violin(vp) => {
                if vp.groups.is_empty() {
                    None
                } else {
                    let cat_min = 0.5;
                    let cat_max = vp.groups.len() as f64 + 0.5;

                    let mut data_min = f64::INFINITY;
                    let mut data_max = f64::NEG_INFINITY;

                    let groups_iter = vp.groups.iter().chain(vp.split_groups.iter());
                    for group in groups_iter {
                        if group.values.is_empty() {
                            continue;
                        }
                        let g_min = group.values.iter().cloned().fold(f64::INFINITY, f64::min);
                        let g_max = group
                            .values
                            .iter()
                            .cloned()
                            .fold(f64::NEG_INFINITY, f64::max);
                        let h = render_utils::usable_bandwidth(vp.bandwidth)
                            .unwrap_or_else(|| render_utils::silverman_bandwidth(&group.values));
                        data_min = data_min.min(g_min - 3.0 * h);
                        data_max = data_max.max(g_max + 3.0 * h);
                    }

                    if vp.horizontal {
                        Some(((data_min, data_max), (cat_min, cat_max)))
                    } else {
                        Some(((cat_min, cat_max), (data_min, data_max)))
                    }
                }
            }
            Plot::Pie(_) => {
                // Centered at (0.0, 0.0) and rendered to fit the layout box
                Some(((-1.0, 1.0), (-1.0, 1.0)))
            }
            Plot::Heatmap(hm) => {
                let rows = hm.data.len();
                let cols = hm.data.first().map_or(0, |row| row.len());
                // Edges that the renderer would use set the extent; the axis scale
                // doesn't change the ends, so linear spacing gives the same span.
                let extent = |edges: &[f64]| {
                    let (a, b) = (edges[0], edges[edges.len() - 1]);
                    (a.min(b), a.max(b))
                };
                fn usable(e: &Option<Vec<f64>>, n: usize) -> Option<&Vec<f64>> {
                    e.as_ref().filter(|e| {
                        e.len() == n + 1
                            && e.iter().all(|v| v.is_finite())
                            && (e.windows(2).all(|w| w[0] < w[1])
                                || e.windows(2).all(|w| w[0] > w[1]))
                    })
                }
                let x = match usable(&hm.x_edges, cols) {
                    Some(e) => extent(e),
                    None => hm.x_range.unwrap_or((0.5, cols as f64 + 0.5)),
                };
                let y = match usable(&hm.y_edges, rows) {
                    Some(e) => extent(e),
                    None => hm.y_range.unwrap_or((0.5, rows as f64 + 0.5)),
                };
                Some((x, y))
            }
            Plot::Histogram2d(h2d) => {
                // Return the physical axis range so the layout is calibrated in
                // data coordinates, matching the physical coords used by the renderer.
                Some((
                    (h2d.x_range.0, h2d.x_range.1),
                    (h2d.y_range.0, h2d.y_range.1),
                ))
            }
            Plot::Band(b) => {
                if b.x.is_empty() {
                    return None;
                }
                let x_min = b.x.iter().cloned().fold(f64::INFINITY, f64::min);
                let x_max = b.x.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let y_min = b.y_lower.iter().cloned().fold(f64::INFINITY, f64::min);
                let y_max = b.y_upper.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::Waterfall(wp) => {
                if wp.bars.is_empty() {
                    return None;
                }
                let x_min = 0.5;
                let x_max = wp.bars.len() as f64 + 0.5;
                let mut running = 0.0_f64;
                let mut y_min = 0.0_f64;
                let mut y_max = 0.0_f64;
                for bar in &wp.bars {
                    match bar.kind {
                        WaterfallKind::Delta => {
                            let base = running;
                            running += bar.value;
                            y_min = y_min.min(base).min(running);
                            y_max = y_max.max(base).max(running);
                        }
                        WaterfallKind::Total => {
                            y_min = y_min.min(0.0).min(running);
                            y_max = y_max.max(0.0).max(running);
                        }
                        WaterfallKind::Difference { from, to } => {
                            y_min = y_min.min(from).min(to);
                            y_max = y_max.max(from).max(to);
                        }
                    }
                }
                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::Strip(sp) => {
                if sp.groups.is_empty() {
                    return None;
                }
                let cat_min = 0.5;
                let cat_max = sp.groups.len() as f64 + 0.5;
                let mut val_min = f64::INFINITY;
                let mut val_max = f64::NEG_INFINITY;
                for g in &sp.groups {
                    for &v in &g.values {
                        val_min = val_min.min(v);
                        val_max = val_max.max(v);
                    }
                }
                if val_min == f64::INFINITY {
                    return None;
                }
                if sp.horizontal {
                    Some(((val_min, val_max), (cat_min, cat_max)))
                } else {
                    Some(((cat_min, cat_max), (val_min, val_max)))
                }
            }
            Plot::Volcano(vp) => {
                if !vp.points.iter().any(|p| p.is_plottable()) {
                    return None;
                }
                let floor = vp.floor();
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                let mut y_max = f64::NEG_INFINITY;
                for p in vp.points.iter().filter(|p| p.is_plottable()) {
                    x_min = x_min.min(p.log2fc);
                    x_max = x_max.max(p.log2fc);
                    let y = -(p.pvalue.max(floor)).log10();
                    y_max = y_max.max(y);
                }
                Some(((x_min, x_max), (0.0, y_max)))
            }
            Plot::Manhattan(mp) => {
                if !mp.points.iter().any(|p| p.is_plottable()) {
                    return None;
                }
                let floor = mp.floor();
                let x_min = mp
                    .spans
                    .iter()
                    .map(|s| s.x_start)
                    .fold(f64::INFINITY, f64::min);
                let x_max = mp
                    .spans
                    .iter()
                    .map(|s| s.x_end)
                    .fold(f64::NEG_INFINITY, f64::max);
                if !x_min.is_finite() {
                    return None;
                }
                // Ensure genome-wide threshold is always visible
                let y_max = mp
                    .points
                    .iter()
                    .filter(|p| p.is_plottable())
                    .map(|p| -(p.pvalue.max(floor)).log10())
                    .fold(mp.genome_wide, f64::max);
                Some(((x_min, x_max), (0.0, y_max)))
            }
            Plot::DotPlot(dp) => {
                if dp.x_categories.is_empty() {
                    return None;
                }
                Some((
                    (0.5, dp.x_categories.len() as f64 + 0.5),
                    (0.5, dp.y_categories.len() as f64 + 0.5),
                ))
            }
            Plot::DicePlot(dp) => {
                if dp.x_categories.is_empty() {
                    return None;
                }
                Some((
                    (0.5, dp.x_categories.len() as f64 + 0.5),
                    (0.5, dp.y_categories.len() as f64 + 0.5),
                ))
            }
            Plot::UpSet(_) => {
                // Dummy bounds — UpSet renders in pixel space and ignores map_x/map_y.
                Some(((0.0, 1.0), (0.0, 1.0)))
            }
            Plot::StackedArea(sa) => {
                if sa.x.is_empty() || sa.series.is_empty() {
                    return None;
                }
                let x_min = sa.x.iter().cloned().fold(f64::INFINITY, f64::min);
                let x_max = sa.x.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let y_max = if sa.normalized {
                    100.0
                } else {
                    sa.column_totals().into_iter().fold(0.0_f64, f64::max)
                };
                Some(((x_min, x_max), (0.0, y_max)))
            }
            Plot::Candlestick(cp) => {
                if cp.candles.is_empty() {
                    return None;
                }
                let continuous = cp.candles.iter().any(|c| c.x.is_some());
                let (x_min, x_max) = if continuous {
                    (
                        cp.candles
                            .iter()
                            .filter_map(|c| c.x)
                            .fold(f64::INFINITY, f64::min),
                        cp.candles
                            .iter()
                            .filter_map(|c| c.x)
                            .fold(f64::NEG_INFINITY, f64::max),
                    )
                } else {
                    (0.5, cp.candles.len() as f64 + 0.5)
                };
                let y_min = cp
                    .candles
                    .iter()
                    .map(|c| c.low)
                    .fold(f64::INFINITY, f64::min);
                let y_max = cp
                    .candles
                    .iter()
                    .map(|c| c.high)
                    .fold(f64::NEG_INFINITY, f64::max);
                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::Contour(cp) => {
                if cp.z.is_empty() {
                    return None;
                }
                let x_min = cp.x_coords.iter().cloned().fold(f64::INFINITY, f64::min);
                let x_max = cp
                    .x_coords
                    .iter()
                    .cloned()
                    .fold(f64::NEG_INFINITY, f64::max);
                let y_min = cp.y_coords.iter().cloned().fold(f64::INFINITY, f64::min);
                let y_max = cp
                    .y_coords
                    .iter()
                    .cloned()
                    .fold(f64::NEG_INFINITY, f64::max);
                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::Chord(_) => {
                // Rendered in pixel space; dummy bounds satisfy Layout::auto_from_plots.
                Some(((0.0, 1.0), (0.0, 1.0)))
            }
            Plot::Sankey(_) => {
                // Rendered in pixel space; dummy bounds satisfy Layout::auto_from_plots.
                Some(((0.0, 1.0), (0.0, 1.0)))
            }
            Plot::PhyloTree(_) => {
                // Rendered in pixel space; dummy bounds satisfy Layout::auto_from_plots.
                Some(((0.0, 1.0), (0.0, 1.0)))
            }
            Plot::Synteny(_) => {
                // Rendered in pixel space; dummy bounds satisfy Layout::auto_from_plots.
                Some(((0.0, 1.0), (0.0, 1.0)))
            }
            Plot::Density(dp) => {
                // Use precomputed curve if available
                if let Some((xs, ys)) = &dp.precomputed {
                    if xs.is_empty() {
                        return None;
                    }
                    let x_min = xs.iter().cloned().fold(f64::INFINITY, f64::min);
                    let x_max = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                    let y_min = if dp.fit_y {
                        ys.iter().cloned().fold(f64::INFINITY, f64::min)
                    } else {
                        0.0
                    };
                    let y_max = ys.iter().cloned().fold(0.0_f64, f64::max);
                    return Some(((x_min, x_max), (y_min, y_max * 1.1)));
                }
                if dp.data.len() < 2 {
                    return None;
                }
                let bw = render_utils::usable_bandwidth(dp.bandwidth)
                    .unwrap_or_else(|| render_utils::silverman_bandwidth(&dp.data));
                let data_min = dp.data.iter().cloned().fold(f64::INFINITY, f64::min);
                let data_max = dp.data.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let x_min = dp.x_lo.unwrap_or(data_min - 3.0 * bw);
                let x_max = dp.x_hi.unwrap_or(data_max + 3.0 * bw);
                // Use the same KDE path as the renderer (including reflection) so
                // bounds() and the rendered curve agree on the peak y value.
                let n = dp.data.len() as f64;
                let norm = 1.0 / (n * bw * (2.0 * std::f64::consts::PI).sqrt());
                let curve = if dp.x_lo.is_some() || dp.x_hi.is_some() {
                    render_utils::simple_kde_reflect(
                        &dp.data,
                        bw,
                        dp.kde_samples,
                        x_min,
                        x_max,
                        dp.x_lo.is_some(),
                        dp.x_hi.is_some(),
                    )
                } else {
                    render_utils::simple_kde(&dp.data, bw, dp.kde_samples)
                };
                let y_max_pdf = curve.iter().map(|(_, y)| y * norm).fold(0.0_f64, f64::max);
                Some(((x_min, x_max), (0.0, y_max_pdf * 1.1)))
            }
            Plot::Ridgeline(rp) => {
                if rp.groups.is_empty() {
                    return None;
                }
                let n = rp.groups.len() as f64;
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                for g in &rp.groups {
                    if g.values.is_empty() {
                        continue;
                    }
                    let bw = render_utils::usable_bandwidth(rp.bandwidth)
                        .unwrap_or_else(|| render_utils::silverman_bandwidth(&g.values));
                    let gmin = g.values.iter().cloned().fold(f64::INFINITY, f64::min);
                    let gmax = g.values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                    x_min = x_min.min(gmin - 3.0 * bw);
                    x_max = x_max.max(gmax + 3.0 * bw);
                }
                if !x_min.is_finite() {
                    return None;
                }
                // y_max must leave room for the top ridge to extend (1+overlap)
                // data units above group 0's center (at y = n).  Half a unit of
                // additional padding keeps it off the very top of the plot area.
                Some(((x_min, x_max), (0.5, n + 1.5 + rp.overlap)))
            }
            Plot::Polar(_) => {
                // Rendered in pixel space; dummy bounds satisfy Layout::auto_from_plots.
                Some(((-1.0, 1.0), (-1.0, 1.0)))
            }
            Plot::Ternary(_) => {
                // Rendered in pixel space; dummy bounds satisfy Layout::auto_from_plots.
                Some(((-1.0, 1.0), (-1.0, 1.0)))
            }
            Plot::Brick(bp) => {
                let rows = if let Some(ref exp) = bp.strigar_exp {
                    exp.len()
                } else {
                    bp.sequences.len()
                };

                let n_rows = rows;

                // STR width for row i (in data units, excluding flanks).
                let str_width = |i: usize| -> f64 {
                    if let Some(ref exp) = bp.strigar_exp {
                        if let Some(ref ml) = bp.motif_lengths {
                            exp.get(i)
                                .map(|s| {
                                    s.chars()
                                        .map(|c| *ml.get(&c).unwrap_or(&1) as f64)
                                        .sum::<f64>()
                                })
                                .unwrap_or(0.0)
                        } else {
                            exp.get(i).map(|s| s.len() as f64).unwrap_or(0.0)
                        }
                    } else {
                        bp.sequences.get(i).map(|s| s.len() as f64).unwrap_or(0.0)
                    }
                };
                let left_len = |i: usize| -> f64 {
                    bp.left_flanks
                        .as_ref()
                        .and_then(|f| f.get(i))
                        .map(|s| s.chars().count() as f64)
                        .unwrap_or(0.0)
                };
                let right_len = |i: usize| -> f64 {
                    bp.right_flanks
                        .as_ref()
                        .and_then(|f| f.get(i))
                        .map(|s| s.chars().count() as f64)
                        .unwrap_or(0.0)
                };

                // For right-anchor, all trailing edges align at max(str_width + right_len).
                // The right-align shift per row is max_right - row_right, which moves shorter
                // rows rightward. x_lo / x_hi must account for this shift.
                use crate::plot::BrickAnchor;
                let right_edges: Vec<f64> =
                    (0..n_rows).map(|i| str_width(i) + right_len(i)).collect();
                let max_right = right_edges.iter().cloned().fold(0.0_f64, f64::max);
                let ra_shift = |i: usize| -> f64 {
                    if bp.anchor == BrickAnchor::Right {
                        max_right - right_edges[i]
                    } else {
                        0.0
                    }
                };

                let row_base_off = |i: usize| -> f64 {
                    let per_row = if let Some(ref offsets) = bp.x_offsets {
                        offsets.get(i).copied().flatten().unwrap_or(bp.x_offset)
                    } else {
                        bp.x_offset
                    };
                    per_row + bp.x_origin
                };

                // x extent: from leftmost flank to rightmost trailing edge across all rows.
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                for i in 0..n_rows {
                    let eff_off = row_base_off(i) - ra_shift(i);
                    lo = lo.min(-left_len(i) - eff_off);
                    hi = hi.max(str_width(i) + right_len(i) - eff_off);
                }
                if !lo.is_finite() {
                    lo = 0.0;
                }
                if !hi.is_finite() {
                    hi = 1.0;
                }

                // CIGAR bars add vertical space, charged only to the rows
                // that draw one. `cigar_layout` is the single source of that
                // arithmetic so the reserved extent matches what is rendered.
                let y_extent = bp.cigar_layout().total_units.max(rows as f64);
                Some(((lo, hi), (0.0, y_extent)))
            }
            Plot::Forest(fp) => {
                if fp.rows.is_empty() {
                    return None;
                }
                let n = fp.rows.len();
                let y_min = 0.5;
                let y_max = n as f64 + 0.5;
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                for row in &fp.rows {
                    x_min = x_min.min(row.ci_lower);
                    x_max = x_max.max(row.ci_upper);
                }
                // Include null value in x range so the reference line is visible
                if let Some(nv) = fp.null_value {
                    x_min = x_min.min(nv);
                    x_max = x_max.max(nv);
                }
                if !x_min.is_finite() {
                    return None;
                }
                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::Scatter3D(_) | Plot::Surface3D(_) | Plot::Quiver3D(_) => {
                Some(((-1.0, 1.0), (-1.0, 1.0)))
            }
            // Pixel-space plot — returns dummy bounds so Layout gets a valid range.
            Plot::Clustermap(_) => Some(((0.0, 1.0), (0.0, 1.0))),
            // Pixel-space composite plot; layout supplied internally via render_multiple.
            Plot::Joint(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            Plot::Raincloud(r) => {
                let n = r.groups.len();
                if n == 0 {
                    return None;
                }
                let all_vals: Vec<f64> = r
                    .groups
                    .iter()
                    .flat_map(|g| g.values.iter().copied())
                    .collect();
                if all_vals.is_empty() {
                    return None;
                }
                let data_min = all_vals.iter().cloned().fold(f64::INFINITY, f64::min);
                let data_max = all_vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let pad = (data_max - data_min) * 0.05 + 0.5;
                if r.horizontal {
                    Some(((data_min - pad, data_max + pad), (0.5, n as f64 + 0.5)))
                } else {
                    Some(((0.5, n as f64 + 0.5), (data_min - pad, data_max + pad)))
                }
            }
            Plot::Survival(sp) => {
                if sp.groups.is_empty() {
                    return None;
                }
                let t_max = crate::plot::survival::max_time(&sp.groups);
                if t_max <= 0.0 {
                    return None;
                }
                // y from 0 to 1 with small padding; x from 0 to t_max with padding
                Some(((0.0, t_max), (0.0, 1.0)))
            }
            Plot::Lollipop(lp) => {
                if lp.points.is_empty() {
                    return None;
                }
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                let mut y_min = lp.baseline;
                let mut y_max = lp.baseline;
                for p in &lp.points {
                    x_min = x_min.min(p.x);
                    x_max = x_max.max(p.x);
                    y_min = y_min.min(p.y);
                    y_max = y_max.max(p.y);
                }
                for d in &lp.domains {
                    x_min = x_min.min(d.x_start);
                    x_max = x_max.max(d.x_end);
                }
                if !lp.domains.is_empty() {
                    y_min = y_min.min(lp.baseline - lp.domain_height);
                }
                if !x_min.is_finite() {
                    return None;
                }
                // Per-point labels are drawn clear of the dot (`dot_radius + 4px`,
                // then the glyphs themselves) entirely in *pixel* space, which
                // `bounds()` has no way to measure. When the tallest labelled point
                // is also the tallest point overall, that text lands above the axis
                // maximum and the plot-area clip rectangle slices its top off.
                // Reserve headroom in data space instead: 8% of the span covers the
                // dot plus a ~9px label at every default figure size, and
                // `auto_nice_range` rounds it out to a real tick from there. Points
                // below the baseline label *downwards*, so pad that end too; the
                // label sits a full line-height lower there, hence the larger share.
                // Only the labelled extremes are padded, so a label well inside the
                // data range leaves the axis untouched.
                let label_pad = (y_max - y_min).abs().max(1.0);
                let labelled_top = lp
                    .points
                    .iter()
                    .filter(|p| p.label.is_some() && p.y >= lp.baseline)
                    .map(|p| p.y)
                    .fold(f64::NEG_INFINITY, f64::max);
                if labelled_top.is_finite() {
                    y_max = y_max.max(labelled_top + label_pad * 0.08);
                }
                let labelled_bottom = lp
                    .points
                    .iter()
                    .filter(|p| p.label.is_some() && p.y < lp.baseline)
                    .map(|p| p.y)
                    .fold(f64::INFINITY, f64::min);
                if labelled_bottom.is_finite() {
                    y_min = y_min.min(labelled_bottom - label_pad * 0.12);
                }
                // Pad x so dots at x=0 aren't clipped by the left axis border.
                let x_span = (x_max - x_min).max(1.0);
                x_min -= x_span * 0.04;
                x_max += x_span * 0.04;
                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::Roc(_) => Some(((0.0, 1.0), (0.0, 1.0))),
            Plot::Pr(_) => Some(((0.0, 1.0), (0.0, 1.0))),
            Plot::Slope(s) => {
                let n = s.points.len();
                if n == 0 {
                    return None;
                }
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                for p in &s.points {
                    x_min = x_min.min(p.before).min(p.after);
                    x_max = x_max.max(p.before).max(p.after);
                }
                if !x_min.is_finite() {
                    return None;
                }
                let pad = (x_max - x_min) * 0.08 + 1e-9;
                Some(((x_min - pad, x_max + pad), (0.5, n as f64 + 0.5)))
            }
            // Pixel-space plot — dummy bounds so auto_from_plots sees it
            Plot::Venn(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            // Pixel-space plot — dummy bounds so auto_from_plots sees it
            Plot::Parallel(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            // Pixel-space plot — no axis bounds needed
            Plot::Mosaic(_) => None,
            Plot::Ecdf(ep) => {
                if ep.groups.is_empty() {
                    return None;
                }
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                for group in &ep.groups {
                    for &v in &group.data {
                        x_min = x_min.min(v);
                        x_max = x_max.max(v);
                    }
                }
                if !x_min.is_finite() {
                    return None;
                }
                Some(((x_min, x_max), (0.0, 1.0)))
            }
            Plot::QQ(qp) => {
                use crate::plot::qq::QQMode;
                use crate::render::render_utils::probit;
                if qp.groups.is_empty() {
                    return None;
                }
                match qp.mode {
                    QQMode::Normal => {
                        let finite: Vec<Vec<f64>> =
                            qp.groups.iter().map(|g| g.finite_data()).collect();
                        let n_max = finite.iter().map(Vec::len).max().unwrap_or(0);
                        if n_max == 0 {
                            return None;
                        }
                        let th_min = probit(0.5 / n_max as f64);
                        let th_max = probit(1.0 - 0.5 / n_max as f64);
                        let mut y_min = f64::INFINITY;
                        let mut y_max = f64::NEG_INFINITY;
                        for &v in finite.iter().flatten() {
                            y_min = y_min.min(v);
                            y_max = y_max.max(v);
                        }
                        if !y_min.is_finite() {
                            return None;
                        }
                        Some(((th_min, th_max), (y_min, y_max)))
                    }
                    QQMode::Genomic => {
                        let n_max = qp.groups.iter().map(|g| g.data.len()).max().unwrap_or(0);
                        if n_max == 0 {
                            return None;
                        }
                        let x_max = (2.0 * n_max as f64).log10();
                        let mut y_max: f64 = 0.0;
                        for g in &qp.groups {
                            for &p in &g.data {
                                if p > 0.0 && p <= 1.0 {
                                    y_max = y_max.max(-p.log10());
                                }
                            }
                        }
                        Some(((0.0, x_max), (0.0, y_max)))
                    }
                }
            }
            Plot::Hexbin(hb) => {
                if hb.x.is_empty() {
                    return None;
                }
                let x0 = hb
                    .x_range
                    .map(|(lo, _)| lo)
                    .unwrap_or_else(|| hb.x.iter().cloned().fold(f64::INFINITY, f64::min));
                let x1 = hb
                    .x_range
                    .map(|(_, hi)| hi)
                    .unwrap_or_else(|| hb.x.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
                let y0 = hb
                    .y_range
                    .map(|(lo, _)| lo)
                    .unwrap_or_else(|| hb.y.iter().cloned().fold(f64::INFINITY, f64::min));
                let y1 = hb
                    .y_range
                    .map(|(_, hi)| hi)
                    .unwrap_or_else(|| hb.y.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
                Some(((x0, x1), (y0, y1)))
            }
            // Pixel-space plots — dummy bounds so auto_from_plots sees them
            Plot::Treemap(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            Plot::Sunburst(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            Plot::Funnel(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            Plot::Rose(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            Plot::Calendar(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            Plot::Bump(bp) => {
                let n = bp.total_series_count();
                let n_time = bp.n_time_points();
                if n == 0 || n_time == 0 {
                    Some(((0.5, 1.5), (0.5, 1.5)))
                } else {
                    Some(((0.5, n_time as f64 + 0.5), (0.5, n as f64 + 0.5)))
                }
            }
            Plot::Pyramid(pp) => {
                let n = pp.n_groups();
                if n == 0 {
                    return None;
                }
                let max_val = pp.max_value();
                if max_val <= 0.0 {
                    return None;
                }
                Some(((-max_val, max_val), (0.5, n as f64 + 0.5)))
            }
            Plot::Waffle(_) => Some(((-1.0, 1.0), (-1.0, 1.0))),
            Plot::Horizon(hp) => {
                let n = hp.series.len();
                if n == 0 {
                    return None;
                }
                let (x_min, x_max) = hp.x_range()?;
                Some(((x_min, x_max), (0.5, n as f64 + 0.5)))
            }
            Plot::Gantt(gp) => {
                let rows = gp.ordered_display_rows();
                let n = rows.len();
                if n == 0 {
                    return None;
                }
                let (x_min, x_max) = gp.x_bounds()?;
                Some(((x_min, x_max), (0.5, n as f64 + 0.5)))
            }
            // LegendPlot renders in its own space — no data bounds.
            Plot::LegendPlot(_) => None,
            // Rendered in pixel space; dummy bounds satisfy Layout::auto_from_plots.
            Plot::Text(_) => Some(((0.0, 1.0), (0.0, 1.0))),
            Plot::Network(_) => Some(((0.0, 1.0), (0.0, 1.0))),
            Plot::Radar(_) => Some(((0.0, 1.0), (0.0, 1.0))),
            Plot::Quiver(q) => {
                if q.arrows.is_empty() {
                    return None;
                }
                // One pass for scale + origin extent; a second pass for
                // endpoint-expanded bounds only when !tight_bounds.
                let (scale, x_min_d, x_max_d, y_min_d, y_max_d) =
                    q.effective_scale_and_data_extent();
                if !x_min_d.is_finite() {
                    return None;
                }
                if q.tight_bounds {
                    return Some(((x_min_d, x_max_d), (y_min_d, y_max_d)));
                }
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                let mut y_min = f64::INFINITY;
                let mut y_max = f64::NEG_INFINITY;
                for a in &q.arrows {
                    let (tail, tip) = q.endpoints_with_scale(a, scale);
                    x_min = x_min.min(tail.0).min(tip.0);
                    x_max = x_max.max(tail.0).max(tip.0);
                    y_min = y_min.min(tail.1).min(tip.1);
                    y_max = y_max.max(tail.1).max(tip.1);
                }
                if !x_min.is_finite() {
                    return None;
                }
                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::Streamgraph(sg) => {
                let geom = sg.compute_geometry()?;
                let x_min = sg.x.iter().cloned().fold(f64::INFINITY, f64::min);
                let x_max = sg.x.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let y_min = geom.baseline.iter().cloned().fold(f64::INFINITY, f64::min);
                let y_max = geom
                    .uppers
                    .last()
                    .map(|u| u.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
                    .unwrap_or(0.0);
                Some(((x_min, x_max), (y_min, y_max)))
            }
            Plot::SequenceLogo(sl) => {
                if sl.n_positions() == 0 {
                    return None;
                }
                Some((sl.x_span(), (0.0, sl.y_max())))
            }
        }
    }

    /// Rough upper-bound on the number of SVG primitives this plot will emit.
    /// Used to pre-allocate the Scene elements vector and avoid repeated reallocs.
    pub fn estimated_primitives(&self) -> usize {
        match self {
            Plot::Scatter(s) => {
                let n = s.data.len();
                let err = if s
                    .data
                    .iter()
                    .any(|p| p.x_err.is_some() || p.y_err.is_some())
                {
                    n * 3
                } else {
                    0
                };
                n + err + 10
            }
            Plot::Line(l) => l.data.len() / 10 + 10,
            Plot::Series(s) => s.values.len() / 10 + 10,
            Plot::Manhattan(m) => m.points.len() + m.spans.len() * 2 + 30,
            Plot::Heatmap(h) => {
                let cells: usize = h.data.iter().map(|r| r.len()).sum();
                (if h.show_values { cells * 2 } else { cells }) + 10
            }
            Plot::Histogram2d(h) => h.bins.iter().map(|r| r.len()).sum::<usize>() + 10,
            Plot::Violin(v) => v.groups.len() * 20 + 10,
            Plot::Bar(b) => b.groups.iter().map(|g| g.bars.len()).sum::<usize>() * 2 + 10,
            Plot::Histogram(h) => h.bins.min(crate::plot::histogram::MAX_BINS) * 2 + 10,
            Plot::Brick(b) => {
                let rows = if b.strigar_exp.is_some() {
                    b.strigar_exp.as_ref().map_or(0, |e| e.len())
                } else {
                    b.sequences.len()
                };
                let avg_cols = b.sequences.first().map_or(10, |s| s.len());
                rows * avg_cols + 10
            }
            Plot::Forest(f) => f.rows.len() * 4 + 5,
            Plot::Scatter3D(s) => s.data.len() + 70,
            Plot::Surface3D(s) => {
                // One face per cell whose corners exist in both adjacent rows.
                let n: usize = s
                    .z_data
                    .windows(2)
                    .map(|w| w[0].len().min(w[1].len()).saturating_sub(1))
                    .sum();
                n + 70
            }
            Plot::Clustermap(c) => {
                let (rows, cols) = c.dims();
                rows * cols + 500
            }
            Plot::Joint(jp) => {
                jp.groups
                    .iter()
                    .map(|g| g.scatter.data.len() * 3 + 200)
                    .sum::<usize>()
                    + 100
            }
            Plot::Raincloud(r) => {
                let total_pts: usize = r.groups.iter().map(|g| g.values.len()).sum();
                r.groups.len() * 30 + total_pts + 10
            }
            Plot::Survival(sp) => sp.groups.iter().map(|g| g.times.len() * 3 + 20).sum(),
            Plot::Lollipop(lp) => lp.points.len() * 2 + lp.domains.len() * 2 + 5,
            Plot::Roc(r) => {
                r.groups
                    .iter()
                    .map(|g| g.raw_predictions.as_ref().map(|p| p.len()).unwrap_or(100) * 2 + 50)
                    .sum::<usize>()
                    + 10
            }
            Plot::Pr(r) => {
                r.groups
                    .iter()
                    .map(|g| g.raw_predictions.as_ref().map(|p| p.len()).unwrap_or(100) * 2 + 50)
                    .sum::<usize>()
                    + 10
            }
            Plot::Slope(s) => s.points.len() * 5 + 10,
            Plot::Venn(v) => v.sets.len() * 10 + 50,
            Plot::Parallel(p) => p.rows.len() + p.axis_names.len() * 10 + 50,
            Plot::Mosaic(mp) => {
                // Only (column, row) pairs with cells draw anything: up to two
                // rects and two label lines with backgrounds each.
                let nc = mp.effective_col_order().len();
                mp.cells.len().saturating_mul(6).saturating_add(nc + 30)
            }
            Plot::Ecdf(ep) => {
                let n: usize = ep.groups.iter().map(|g| g.data.len()).sum();
                let band = if ep.show_confidence_band { n * 4 } else { 0 };
                let rug = if ep.show_rug { n } else { 0 };
                ep.groups.len() * 2 + n * 2 + band + rug + 20
            }
            Plot::QQ(qp) => {
                let n: usize = qp.groups.iter().map(|g| g.data.len()).sum();
                let band = if qp.show_ci_band { n * 4 } else { 0 };
                qp.groups.len() * 2 + n + band + 20
            }
            Plot::Network(n) => n.nodes.len() * 2 + n.edges.len() * 3 + 20,
            Plot::Radar(r) => {
                r.series.len() * (r.axes.len() + 2)
                    + r.grid_lines.min(MAX_COUNT_OPTION) * r.axes.len()
                    + 30
            }
            Plot::Streamgraph(sg) => {
                if sg.cell_count() > crate::plot::streamgraph::MAX_STREAM_CELLS {
                    20
                } else {
                    sg.series.len() * (sg.x.len() * 3 + 2) + 20
                }
            }
            Plot::Hexbin(hb) => hb.n_bins.saturating_mul(hb.n_bins) / 2,
            Plot::Treemap(tm) => tm.node_count() * 3 + 10,
            Plot::Sunburst(sb) => sb.node_count() * 2 + 10,
            Plot::Bump(bp) => bp.rank_value_count().saturating_mul(3) + 20,
            Plot::Funnel(fp) => fp.stage_count() * 6 + 20,
            Plot::Rose(rp) => {
                rp.n_sectors() * rp.series.len().max(1) * 2
                    + rp.grid_lines.min(MAX_COUNT_OPTION) * 2
                    + rp.n_sectors()
                    + 20
            }
            Plot::Calendar(cp) => cp.data.len() + 100,
            Plot::Pyramid(pp) => pp.series.len() * pp.n_groups() * 4 + 20,
            Plot::Waffle(wp) => wp.drawable_cells().unwrap_or(0) + 10,
            Plot::Horizon(hp) => {
                let n = hp.series.len();
                let pts_per_series = hp.series.first().map(|s| s.x.len()).unwrap_or(100);
                n * hp.n_bands.min(MAX_COUNT_OPTION) * 2 * pts_per_series / 10 + 20
            }
            Plot::Gantt(gp) => gp.tasks.len() * 5 + 20,
            Plot::Text(tp) => tp.body.lines().count() * 2 + 10,
            Plot::Quiver(q) => q.arrows.len() * 2 + 10,
            Plot::SequenceLogo(sl) => sl.n_positions() * sl.letters.len() * 12 + 40,
            Plot::Quiver3D(q) => q.arrows.len() + 70,
            _ => 100,
        }
    }

    /// `bw_mode` forces every colorbar's colormap to the BW grey ramp, matching
    /// the data fills the renderer draws when BW mode is on (see e.g. `add_heatmap`),
    /// so the colorbar and the data it labels stay in sync. Exception: `Scatter3D`'s
    /// colorbar is suppressed entirely (`None`) in BW mode, because its point fills
    /// already ignore `z_colormap` in favor of a flat marker color — showing a
    /// colorbar for a mapping the renderer no longer uses would be misleading.
    pub fn colorbar_info(&self, bw_mode: bool) -> Option<ColorBarInfo> {
        let cmap_of = |c: &ColorMap| -> ColorMap {
            if bw_mode {
                crate::render::bw::bw_colormap()
            } else {
                c.clone()
            }
        };
        match self {
            Plot::Heatmap(hm) => {
                let min = hm
                    .data
                    .iter()
                    .flatten()
                    .cloned()
                    .filter(|v| v.is_finite())
                    .fold(f64::INFINITY, f64::min);
                let max = hm
                    .data
                    .iter()
                    .flatten()
                    .cloned()
                    .filter(|v| v.is_finite())
                    .fold(f64::NEG_INFINITY, f64::max);
                colorbar_linear(&cmap_of(&hm.color_map), min, max, hm.legend_label.clone())
            }
            Plot::Histogram2d(h2d) => {
                let max_count = h2d.bins.iter().flatten().copied().max().unwrap_or(1) as f64;
                let cmap = cmap_of(&h2d.color_map);
                let log_scale = h2d.log_count;
                if log_scale {
                    // Colorbar in log₁₀ space: ticks at integer powers of 10 labelled
                    // with the actual count value so users can read off "this color = N cells".
                    // Positions live in log space; the raw counts are supplied as values so
                    // `add_colorbar_at` formats them through `with_colorbar_tick_format`.
                    let log_max = (max_count + 1.0).log10();
                    let tick_values: Vec<(f64, f64)> = {
                        let mut v = vec![(0.0_f64, 0.0_f64)];
                        v.extend(
                            render_utils::decades_up_to(max_count)
                                .map(|count| ((count + 1.0).log10(), count)),
                        );
                        // Always include max_count at the top
                        v.push((log_max, max_count));
                        v.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
                        v
                    };
                    Some(ColorBarInfo {
                        map_fn: Arc::new(move |t| {
                            // t is a log₁₀ value in [0, log_max]
                            cmap.map((t / log_max).clamp(0.0, 1.0))
                        }),
                        min_value: 0.0,
                        max_value: log_max,
                        label: Some("log\u{2081}\u{2080}(Count + 1)".to_string()),
                        tick_labels: None,
                        tick_values: Some(tick_values),
                    })
                } else {
                    Some(ColorBarInfo {
                        map_fn: Arc::new(move |t| cmap.map((t / max_count).clamp(0.0, 1.0))),
                        min_value: 0.0,
                        max_value: max_count,
                        label: Some("Count".to_string()),
                        tick_labels: None,
                        tick_values: None,
                    })
                }
            }
            Plot::DotPlot(dp) => {
                let label = dp.color_legend_label.clone()?;
                let (min, max) = dp.color_range.unwrap_or_else(|| dp.color_extent());
                colorbar_linear(&cmap_of(&dp.color_map), min, max, Some(label))
            }
            Plot::DicePlot(dp) => {
                let label = dp.fill_legend_label.clone()?;
                let (min, max) = dp.fill_range.unwrap_or_else(|| dp.fill_extent());
                colorbar_linear(&cmap_of(&dp.color_map), min, max, Some(label))
            }
            Plot::Contour(cp) => {
                if !cp.filled {
                    return None;
                }
                let (z_min, z_max) = cp.z_range();
                colorbar_linear(
                    &cmap_of(&cp.color_map),
                    z_min,
                    z_max,
                    cp.legend_label.clone(),
                )
            }
            Plot::Clustermap(cm) => {
                // Categorical cells and binned values get a swatch legend instead.
                if !cm.uses_colorbar() || cm.data.is_empty() || cm.data.iter().all(|r| r.is_empty())
                {
                    return None;
                }
                // Cells are coloured by the normalised values (e.g. row z-scores), so the
                // colorbar must span those, not the raw data.
                let fixed = cm.shape_fixed();
                let cm = fixed.as_ref().unwrap_or(cm);
                let values =
                    crate::render::render::apply_normalization(cm.data.clone(), &cm.normalization);
                let min = values
                    .iter()
                    .flatten()
                    .cloned()
                    .filter(|v| v.is_finite())
                    .fold(f64::INFINITY, f64::min);
                let max = values
                    .iter()
                    .flatten()
                    .cloned()
                    .filter(|v| v.is_finite())
                    .fold(f64::NEG_INFINITY, f64::max);
                colorbar_linear(&cmap_of(&cm.color_map), min, max, cm.legend_label.clone())
            }
            Plot::Surface3D(s) => colorbar_from_z(
                &cmap_of(s.z_colormap.as_ref()?),
                s.data_ranges()?,
                s.box3d.z_label.clone(),
            ),
            Plot::Scatter3D(s) => {
                if bw_mode {
                    // Points render as a flat marker color in BW mode (see add_scatter3d),
                    // ignoring z_colormap entirely — a colorbar for an unused mapping
                    // would be misleading, so suppress it.
                    return None;
                }
                colorbar_from_z(
                    s.z_colormap.as_ref()?,
                    s.data_ranges()?,
                    s.box3d.z_label.clone(),
                )
            }
            Plot::Quiver(q) => {
                let cmap = cmap_of(q.color_map.as_ref()?);
                let (min, max) = q.color_range.unwrap_or_else(|| q.magnitude_extent());
                colorbar_linear(&cmap, min, max, q.color_legend_label.clone())
            }
            // SequenceLogo uses a discrete letter legend, never a continuous colorbar.
            Plot::SequenceLogo(_) => None,
            Plot::Quiver3D(q) => {
                let cmap = cmap_of(q.color_map.as_ref()?);
                let (min, max) = q.color_range.unwrap_or_else(|| q.magnitude_extent());
                colorbar_linear(&cmap, min, max, q.color_legend_label.clone())
            }
            // Hexbin draws its own colorbar inside add_hexbin (values are only known
            // after binning).  Return None here so the generic colorbar loop in
            // render_multiple does not attempt to draw a second, placeholder bar.
            // The layout margin is set via the explicit has_colorbar check in layout.rs.
            _ => None,
        }
    }
}
