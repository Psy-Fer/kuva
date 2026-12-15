use std::collections::HashMap;

use crate::render::layout::TickFormat;

/// How ribbon colors are assigned in a Sankey diagram.
#[derive(Debug, Clone)]
pub enum SankeyLinkColor {
    /// Ribbon inherits source node color (default).
    Source,
    /// SVG linearGradient from source to target color.
    Gradient,
    /// Use `SankeyLink.color` field per link.
    PerLink,
}

/// Most nodes a Sankey diagram may have for [`SankeyNodeOrder::CrossingReduction`]
/// to run. The ordering search uses an n x n distance table and time growing
/// with about the cube of the node count; a larger diagram keeps input order.
pub const MAX_CROSSING_REDUCTION_NODES: usize = 500;

/// Most cells (axes times alluvia) an alluvial diagram may have for
/// [`SankeyNodeOrder::CrossingReduction`] to run. Each candidate ordering is
/// scored over every alluvium on every axis; a larger diagram keeps input
/// order.
pub const MAX_CROSSING_REDUCTION_CELLS: usize = 2_000_000;

/// How nodes are ordered within each Sankey column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SankeyNodeOrder {
    /// Preserve insertion order within each column.
    Input,
    /// Reduce weighted link crossings using a wompwomp-style TSP cycle and
    /// Fenwick-scored objective evaluation.
    ///
    /// A diagram with more than [`MAX_CROSSING_REDUCTION_NODES`] nodes, or an
    /// alluvial diagram with more than [`MAX_CROSSING_REDUCTION_CELLS`] axes
    /// times alluvia, keeps input order, and rendering adds a
    /// `sankey.order_skipped` warning. When scoring every rotation of the node
    /// cycle would cost too much, only some evenly spaced rotations are scored
    /// and rendering adds a `sankey.order_partial` warning.
    CrossingReduction,
    /// Same as [`CrossingReduction`](Self::CrossingReduction). Kept so existing code and CLI
    /// commands still work. It used to try an external Python NeighborNet backend; that was
    /// removed because running a program while rendering was unsafe (a module planted in the
    /// working directory could run as the user). Ordering is always done in Rust.
    Neighbornet,
}

/// How Sankey node colors are assigned when no explicit per-node colors exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SankeyNodeColoring {
    /// Reuse one palette color per visible label.
    Label,
    /// Match wompwomp's left-to-right parent-propagation rule.
    Left,
}

/// A node in a Sankey diagram.
#[derive(Debug, Clone)]
pub struct SankeyNode {
    pub id: String,
    pub label: String,
    pub color: Option<String>,
    pub column: Option<usize>,
}

/// A directed flow link between two nodes.
#[derive(Debug, Clone)]
pub struct SankeyLink {
    /// Index into the nodes vec.
    pub source: usize,
    /// Index into the nodes vec.
    pub target: usize,
    pub value: f64,
    /// Used when `SankeyLinkColor::PerLink`.
    pub color: Option<String>,
}

/// A weighted alluvium spanning multiple ordered axes.
#[derive(Debug, Clone)]
pub struct SankeyAlluvium {
    pub nodes: Vec<usize>,
    pub value: f64,
}

/// A Sankey diagram: nodes arranged in columns, connected by tapered ribbons.
#[derive(Debug, Clone)]
pub struct SankeyPlot {
    pub nodes: Vec<SankeyNode>,
    pub links: Vec<SankeyLink>,
    pub alluvia: Vec<SankeyAlluvium>,
    pub axis_names: Option<Vec<String>>,
    pub link_color: SankeyLinkColor,
    pub node_order: SankeyNodeOrder,
    pub node_coloring: SankeyNodeColoring,
    pub node_order_seed: u64,
    pub palette: Option<Vec<String>>,
    pub left_color_cutoff: f64,
    /// Ribbon fill opacity (default 0.5).
    pub link_opacity: f64,
    /// Node rectangle width in pixels (default 20.0).
    pub node_width: f64,
    /// Minimum gap between nodes in a column in pixels (default 8.0).
    pub node_gap: f64,
    /// If set, adds one legend entry per node.
    pub legend_label: Option<String>,
    /// Show the absolute flow value on each ribbon (default false).
    pub flow_labels: bool,
    /// Show each flow as a percentage of its source node's total outflow (default false).
    /// Takes priority over `flow_labels` when both are set.
    pub flow_percent: bool,
    /// Number format for absolute flow labels (default `Auto`).
    pub flow_label_format: TickFormat,
    /// Optional unit suffix appended to absolute labels, e.g. `"reads"` → `"1 200 reads"`.
    pub flow_label_unit: Option<String>,
    /// Minimum ribbon height in pixels required to render a label.
    /// Set to `0.0` to always show labels regardless of ribbon size (default `8.0`).
    pub flow_label_min_height: f64,
    /// Lookup tables the builder methods use to find nodes by id and links by
    /// endpoints. See [`SankeyIndex`].
    index: SankeyIndex,
}

/// Lookup tables for the builder methods, so adding a link or alluvium doesn't
/// scan every node and link.
///
/// The public `nodes` and `links` fields can still be edited directly. Entries
/// appended directly are indexed on the next builder call; a shorter list, or a
/// change to the last indexed entry, makes the index rebuild; and every hit is
/// checked against the entry it points to (a mismatch rebuilds the index).
/// Known hole: changing a node's `id`, or a link's endpoints or colour, in place
/// to new values anywhere but the end is not noticed, so a later builder call
/// may add a new node or link where a full scan would have found the edited
/// one.
#[derive(Clone, Default)]
struct SankeyIndex {
    /// Node id -> index of the first node with that id.
    nodes: HashMap<String, usize>,
    /// How many of `SankeyPlot::nodes` are in `nodes`.
    nodes_seen: usize,
    /// Id of the last node indexed, to notice a node replaced at the end.
    last_node: Option<String>,
    /// (source, target) -> index of the first link between them with no colour.
    links: HashMap<(usize, usize), usize>,
    /// How many of `SankeyPlot::links` are in `links`.
    links_seen: usize,
    /// Endpoints and colour state of the last link indexed.
    last_link: Option<(usize, usize, bool)>,
}

impl std::fmt::Debug for SankeyIndex {
    // Counts only: the maps' iteration order isn't stable.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SankeyIndex")
            .field("nodes_seen", &self.nodes_seen)
            .field("links_seen", &self.links_seen)
            .finish()
    }
}

impl Default for SankeyPlot {
    fn default() -> Self {
        Self::new()
    }
}

impl SankeyPlot {
    pub fn new() -> Self {
        Self {
            nodes: vec![],
            links: vec![],
            alluvia: vec![],
            axis_names: None,
            link_color: SankeyLinkColor::Source,
            node_order: SankeyNodeOrder::Input,
            node_coloring: SankeyNodeColoring::Label,
            node_order_seed: 42,
            palette: None,
            left_color_cutoff: 0.5,
            link_opacity: 0.5,
            node_width: 20.0,
            node_gap: 8.0,
            legend_label: None,
            flow_labels: false,
            flow_percent: false,
            flow_label_format: TickFormat::Auto,
            flow_label_unit: None,
            flow_label_min_height: 8.0,
            index: SankeyIndex::default(),
        }
    }

    /// Find an existing node by internal id, or insert a new one and return its index.
    fn node_index_internal(&mut self, id: &str, label: &str, column: Option<usize>) -> usize {
        if let Some(idx) = self.find_node(id) {
            return idx;
        }
        let idx = self.nodes.len();
        self.nodes.push(SankeyNode {
            id: id.to_string(),
            label: label.to_string(),
            color: None,
            column,
        });
        self.sync_node_index();
        idx
    }

    /// Declare a node explicitly (no-op if it already exists).
    pub fn with_node<S: Into<String>>(mut self, label: S) -> Self {
        let label = label.into();
        self.node_index_internal(&label, &label, None);
        self
    }

    /// Set the color for a node, creating it if absent.
    pub fn with_node_color<S: Into<String>, C: Into<String>>(mut self, label: S, color: C) -> Self {
        let label = label.into();
        let idx = self.node_index_internal(&label, &label, None);
        self.nodes[idx].color = Some(color.into());
        self
    }

    /// Pin a node to a specific column, creating it if absent.
    ///
    /// If any column is at or past the number of nodes, the columns that are
    /// used are numbered in order from 0 when drawing, which removes the empty
    /// ones, and rendering adds a `sankey.columns_compacted` warning.
    pub fn with_node_column<S: Into<String>>(mut self, label: S, col: usize) -> Self {
        let label = label.into();
        let idx = self.node_index_internal(&label, &label, Some(col));
        self.nodes[idx].column = Some(col);
        self
    }

    /// Add a link, auto-creating nodes by label if needed.
    pub fn with_link<S: Into<String>>(
        mut self,
        source: S,
        target: S,
        value: impl Into<f64>,
    ) -> Self {
        let src_label = source.into();
        let tgt_label = target.into();
        let src = self.node_index_internal(&src_label, &src_label, None);
        let tgt = self.node_index_internal(&tgt_label, &tgt_label, None);
        self.links.push(SankeyLink {
            source: src,
            target: tgt,
            value: value.into(),
            color: None,
        });
        self.sync_link_index();
        self
    }

    /// Add a link with an explicit per-link color.
    pub fn with_link_colored<S: Into<String>, C: Into<String>>(
        mut self,
        source: S,
        target: S,
        value: impl Into<f64>,
        color: C,
    ) -> Self {
        let src_label = source.into();
        let tgt_label = target.into();
        let src = self.node_index_internal(&src_label, &src_label, None);
        let tgt = self.node_index_internal(&tgt_label, &tgt_label, None);
        self.links.push(SankeyLink {
            source: src,
            target: tgt,
            value: value.into(),
            color: Some(color.into()),
        });
        self.sync_link_index();
        self
    }

    /// Bulk add links from an iterator of `(source_label, target_label, value)`.
    pub fn with_links<S, V, I>(mut self, links: I) -> Self
    where
        S: Into<String>,
        V: Into<f64>,
        I: IntoIterator<Item = (S, S, V)>,
    {
        for (src, tgt, val) in links {
            self = self.with_link(src, tgt, val);
        }
        self
    }

    /// Set display/canonical names for alluvium axes in input order.
    pub fn with_axis_names<S, I>(mut self, axis_names: I) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        self.axis_names = Some(axis_names.into_iter().map(Into::into).collect());
        self
    }

    /// Index nodes appended since the last call; rebuild if the list shrank.
    fn sync_node_index(&mut self) {
        let index = &mut self.index;
        let last_changed = index.nodes_seen > 0
            && self.nodes.get(index.nodes_seen - 1).map(|n| &n.id) != index.last_node.as_ref();
        if self.nodes.len() < index.nodes_seen || last_changed {
            index.nodes.clear();
            index.nodes_seen = 0;
        }
        for (i, node) in self.nodes.iter().enumerate().skip(index.nodes_seen) {
            index.nodes.entry(node.id.clone()).or_insert(i);
        }
        index.nodes_seen = self.nodes.len();
        index.last_node = self.nodes.last().map(|n| n.id.clone());
    }

    /// The first node with this id, as `nodes.iter().position(..)` gives it.
    fn find_node(&mut self, id: &str) -> Option<usize> {
        self.sync_node_index();
        match self.index.nodes.get(id) {
            Some(&i) if self.nodes.get(i).is_some_and(|n| n.id == id) => Some(i),
            Some(_) => {
                // A node was edited in place: rebuild from scratch.
                self.index.nodes.clear();
                self.index.nodes_seen = 0;
                self.sync_node_index();
                self.index.nodes.get(id).copied()
            }
            None => None,
        }
    }

    /// Index links appended since the last call; rebuild if the list shrank.
    fn sync_link_index(&mut self) {
        let index = &mut self.index;
        let key = |l: &SankeyLink| (l.source, l.target, l.color.is_none());
        let last_changed = index.links_seen > 0
            && self.links.get(index.links_seen - 1).map(key) != index.last_link;
        if self.links.len() < index.links_seen || last_changed {
            index.links.clear();
            index.links_seen = 0;
        }
        for (i, link) in self.links.iter().enumerate().skip(index.links_seen) {
            if link.color.is_none() {
                index.links.entry((link.source, link.target)).or_insert(i);
            }
        }
        index.links_seen = self.links.len();
        index.last_link = self.links.last().map(key);
    }

    /// The first uncoloured link from `source` to `target`.
    fn find_plain_link(&mut self, source: usize, target: usize) -> Option<usize> {
        self.sync_link_index();
        let matches =
            |l: &SankeyLink| l.source == source && l.target == target && l.color.is_none();
        match self.index.links.get(&(source, target)) {
            Some(&i) if self.links.get(i).is_some_and(matches) => Some(i),
            Some(_) => {
                self.index.links.clear();
                self.index.links_seen = 0;
                self.sync_link_index();
                self.index.links.get(&(source, target)).copied()
            }
            None => None,
        }
    }

    fn add_or_accumulate_link(&mut self, source: usize, target: usize, value: f64) {
        if let Some(i) = self.find_plain_link(source, target) {
            self.links[i].value += value;
        } else {
            self.links.push(SankeyLink {
                source,
                target,
                value,
                color: None,
            });
            self.sync_link_index();
        }
    }

    /// Add a weighted alluvium spanning multiple ordered axes.
    pub fn with_alluvium<S, I>(mut self, strata: I, value: impl Into<f64>) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        let value = value.into();
        let mut nodes = Vec::new();
        for (axis_idx, raw) in strata.into_iter().enumerate() {
            let label = raw.into();
            let id = format!("{axis_idx}~~{label}");
            let node_idx = self.node_index_internal(&id, &label, Some(axis_idx));
            self.nodes[node_idx].column = Some(axis_idx);
            nodes.push(node_idx);
        }
        if nodes.len() >= 2 {
            for pair in nodes.windows(2) {
                self.add_or_accumulate_link(pair[0], pair[1], value);
            }
        }
        self.alluvia.push(SankeyAlluvium { nodes, value });
        self
    }

    /// Bulk add weighted alluvia from an iterator of `(strata, value)`.
    pub fn with_alluvia<S, I, J>(mut self, alluvia: J) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
        J: IntoIterator<Item = (I, f64)>,
    {
        for (strata, value) in alluvia {
            self = self.with_alluvium(strata, value);
        }
        self
    }

    /// Use gradient ribbons (linearGradient from source to target color).
    pub fn with_gradient_links(mut self) -> Self {
        self.link_color = SankeyLinkColor::Gradient;
        self
    }

    /// Use per-link colors (falls back to source color if link.color is None).
    pub fn with_per_link_colors(mut self) -> Self {
        self.link_color = SankeyLinkColor::PerLink;
        self
    }

    /// Choose how nodes are ordered within each column.
    pub fn with_node_order(mut self, order: SankeyNodeOrder) -> Self {
        self.node_order = order;
        self
    }

    /// Choose how node colors are assigned when explicit node colors are absent.
    pub fn with_node_coloring(mut self, coloring: SankeyNodeColoring) -> Self {
        self.node_coloring = coloring;
        self
    }

    /// Set the RNG seed used by crossing-reduction ordering.
    pub fn with_node_order_seed(mut self, seed: u64) -> Self {
        self.node_order_seed = seed;
        self
    }

    /// Minimize weighted crossings within columns using a wompwomp-style TSP
    /// cycle with Fenwick-scored objective evaluation.
    pub fn with_crossing_reduction(mut self) -> Self {
        self.node_order = SankeyNodeOrder::CrossingReduction;
        self
    }

    /// Same as [`with_crossing_reduction`](Self::with_crossing_reduction); see
    /// [`SankeyNodeOrder::Neighbornet`].
    pub fn with_neighbornet(mut self) -> Self {
        self.node_order = SankeyNodeOrder::Neighbornet;
        self
    }

    /// Match wompwomp's left-to-right color propagation.
    pub fn with_left_coloring(mut self) -> Self {
        self.node_coloring = SankeyNodeColoring::Left;
        self
    }

    /// Override the palette used for fallback Sankey node colors.
    pub fn with_palette(mut self, colors: Vec<String>) -> Self {
        self.palette = Some(colors);
        self
    }

    /// Set the parent-share threshold used by left coloring. Default: 0.5.
    pub fn with_left_color_cutoff(mut self, cutoff: f64) -> Self {
        self.left_color_cutoff = cutoff;
        self
    }

    pub fn with_link_opacity(mut self, opacity: f64) -> Self {
        self.link_opacity = opacity;
        self
    }

    pub fn with_node_width(mut self, width: f64) -> Self {
        self.node_width = width;
        self
    }

    pub fn with_node_gap(mut self, gap: f64) -> Self {
        self.node_gap = gap;
        self
    }

    pub fn with_legend<S: Into<String>>(mut self, label: S) -> Self {
        self.legend_label = Some(label.into());
        self
    }

    /// Show the absolute flow value on each ribbon.
    /// Combine with [`with_flow_label_format`](Self::with_flow_label_format) and
    /// [`with_flow_label_unit`](Self::with_flow_label_unit) as needed.
    pub fn with_flow_labels(mut self) -> Self {
        self.flow_labels = true;
        self
    }

    /// Show each flow as a percentage of its source node's total outflow.
    /// Takes priority over [`with_flow_labels`](Self::with_flow_labels) when both are set.
    pub fn with_flow_percent(mut self) -> Self {
        self.flow_percent = true;
        self
    }

    /// Number format for absolute flow labels (default: [`TickFormat::Auto`]).
    /// Has no effect when [`with_flow_percent`](Self::with_flow_percent) is active.
    pub fn with_flow_label_format(mut self, fmt: TickFormat) -> Self {
        self.flow_label_format = fmt;
        self
    }

    /// Append a unit string to each absolute flow label, e.g. `"reads"` → `"1200 reads"`.
    /// Has no effect in percent mode.
    pub fn with_flow_label_unit<S: Into<String>>(mut self, unit: S) -> Self {
        self.flow_label_unit = Some(unit.into());
        self
    }

    /// Minimum ribbon height in pixels required to render a flow label.
    /// Set to `0.0` to always show labels regardless of ribbon size (default: `8.0`).
    pub fn with_flow_label_min_height(mut self, min_h: f64) -> Self {
        self.flow_label_min_height = min_h;
        self
    }
}

#[cfg(test)]
mod index_tests {
    use super::*;

    fn ids(s: &SankeyPlot) -> Vec<&str> {
        s.nodes.iter().map(|n| n.id.as_str()).collect()
    }

    #[test]
    fn builders_reuse_nodes_and_accumulate_links() {
        let s = SankeyPlot::new()
            .with_alluvium(["x", "y"], 1.0)
            .with_alluvium(["x", "y"], 2.0)
            .with_link("p", "q", 4.0)
            .with_link("p", "q", 5.0);
        assert_eq!(ids(&s), ["0~~x", "1~~y", "p", "q"]);
        // Alluvia accumulate; with_link always adds a link.
        let v: Vec<f64> = s.links.iter().map(|l| l.value).collect();
        assert_eq!(v, [3.0, 4.0, 5.0]);
    }

    #[test]
    fn nodes_pushed_directly_are_found() {
        let mut s = SankeyPlot::new().with_node("a");
        s.nodes.push(SankeyNode {
            id: "b".into(),
            label: "b".into(),
            color: None,
            column: None,
        });
        let s = s.with_link("a", "b", 1.0);
        assert_eq!(ids(&s), ["a", "b"]);
        assert_eq!((s.links[0].source, s.links[0].target), (0, 1));
    }

    #[test]
    fn removed_nodes_rebuild_the_index() {
        let mut s = SankeyPlot::new()
            .with_node("a")
            .with_node("b")
            .with_node("c");
        s.nodes.truncate(1);
        s.nodes.push(SankeyNode {
            id: "c".into(),
            label: "c".into(),
            color: None,
            column: None,
        });
        // "c" is now at index 1, and "b" is gone.
        let s = s.with_node_color("c", "red").with_node("b");
        assert_eq!(ids(&s), ["a", "c", "b"]);
        assert_eq!(s.nodes[1].color.as_deref(), Some("red"));
    }

    #[test]
    fn swapped_nodes_are_found_at_their_new_index() {
        let mut s = SankeyPlot::new().with_node("a").with_node("b");
        s.nodes.swap(0, 1);
        let s = s.with_node_color("a", "red");
        assert_eq!(ids(&s), ["b", "a"]);
        assert_eq!(s.nodes[1].color.as_deref(), Some("red"));
    }

    #[test]
    fn a_node_replaced_at_the_end_is_found() {
        let mut s = SankeyPlot::new().with_node("a").with_node("b");
        s.nodes.pop();
        s.nodes.push(SankeyNode {
            id: "z".into(),
            label: "z".into(),
            color: None,
            column: None,
        });
        let s = s.with_node_color("z", "red").with_node("b");
        assert_eq!(ids(&s), ["a", "z", "b"]);
        assert_eq!(s.nodes[1].color.as_deref(), Some("red"));
    }

    #[test]
    fn a_link_coloured_in_place_stops_accumulating() {
        let mut s = SankeyPlot::new().with_alluvium(["x", "y"], 1.0);
        s.links[0].color = Some("red".into());
        let s = s.with_alluvium(["x", "y"], 2.0);
        let v: Vec<f64> = s.links.iter().map(|l| l.value).collect();
        assert_eq!(v, [1.0, 2.0]);
    }
}
