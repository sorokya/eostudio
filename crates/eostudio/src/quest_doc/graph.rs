//! Read-only state-flow graph model and Canvas drawing (M8 D, DESIGN.md §6.6).
//!
//! States become boxes with their description; transitions come from rule
//! `goto`s and actions that change state (`SetState`, plus `End`/`Reset`/
//! `ResetDaily` when they target declared states). Edges are labelled with a
//! short plain-language phrase for the rule/action, using resolved record
//! names, and keep the raw source call for the hover tooltip. Layout is
//! automatic layered left-to-right from the quest's root state, wrapping into
//! bands of columns when a quest is very deep so large quests still fit a
//! 1024×768 window; unreachable states are marked in red and placed in a final
//! column.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bevel::{Color, Drawing, Point, Rect};
use eostudio_core::project::Project;
use eostudio_quest::{
    Analysis, ArgValue, Call, Dialect, ParamType, Quest, QuestEnv, RefKind, RuleAction, Span,
    State, SymbolicRef,
};

pub const NODE_WIDTH: f32 = 184.0;
/// Boxes grow wider when a state name needs it, up to this width.
const MAX_NODE_WIDTH: f32 = 300.0;
/// Height of a node with a title and two description lines (the maximum
/// content height). Title-only nodes use a compact height instead.
pub const NODE_HEIGHT: f32 = 54.0;
/// Compact height of a node that has only a title and no description.
const NODE_TITLE_HEIGHT: f32 = 30.0;
/// Height of a node with a title and one description line (or an unreachable
/// marker).
const NODE_ONE_LINE_HEIGHT: f32 = 38.0;
/// Minimum horizontal gap between two layer columns. Wider labels grow the gap
/// further so their wrapped lines fit instead of being cut mid-word.
const MIN_GAP_X: f32 = 160.0;
/// Below this scale boxes and labels stop being comfortably legible; when a
/// whole graph cannot fit at this zoom, open at full 100% scale with the start
/// state in view and let the user pan.
pub const LEGIBLE_ZOOM: f32 = 0.75;
/// Zoom used when the whole graph cannot fit legibly: full-size boxes and text.
const FALLBACK_ZOOM: f32 = 1.0;
const GAP_Y: f32 = 16.0;
/// Vertical room between wrapped column bands: enough for a cross-band edge
/// and its label without touching the boxes above or below.
const BAND_GAP_Y: f32 = 52.0;
const MARGIN: f32 = 20.0;
const FIT_PADDING: f32 = 4.0;
const UNREACHABLE_GAP_X: f32 = 40.0;
/// Seven columns is the Ayla's Quest layer count and keeps node boxes readable
/// in a 1024×768 fit-to-view graph. Deeper quests wrap into bands of this many
/// columns instead of shrinking into an unreadable strip.
const MAX_COLUMNS_PER_BAND: usize = 7;
/// Padding on each side of an edge label's text.
const LABEL_PAD_X: f32 = 4.0;
const LABEL_LINE_HEIGHT: i32 = 13;
/// Horizontal spacing between independent routing channels inside a column
/// gap or outer margin.
const CHANNEL_SPACING: f32 = 7.0;
const CHANNEL_EDGE_PAD: f32 = 12.0;
/// Distance from the bottom node row of a band to its first routing lane,
/// the vertical spacing between lanes (one per special edge) and the room
/// left below the last lane before the next band.
const LANE_FIRST_OFFSET: f32 = 24.0;
const LANE_SPACING: f32 = 30.0;
const LANE_BOTTOM_PAD: f32 = 16.0;
/// Minimum clearance kept between the canvas edge and the top-left corner
/// when the graph opens larger than the view.
const VIEW_MARGIN: f32 = 12.0;
/// Short final orthogonal run into the target box for a forward edge whose
/// endpoints have different heights.
const FORWARD_JOG_GAP: f32 = 14.0;
/// Maximum measured width of one wrapped label line. Longer labels wrap to
/// two lines; only a genuinely huge label ellipsizes its last line.
const LABEL_MAX_LINE_WIDTH: f32 = 210.0;
const MIN_ZOOM: f32 = 0.05;

pub const BACKGROUND: Color = Color::rgb(0xf7_f8_f5);
const NODE_FILL: Color = Color::rgb(0xf2_f6_fb);
const NODE_HOVER: Color = Color::rgb(0xe4_ef_fc);
const NODE_SELECTED: Color = Color::rgb(0xd8_e8_ff);
const NODE_BORDER: Color = Color::rgb(0x35_50_70);
const NODE_TITLE: Color = Color::rgb(0x14_24_3a);
const NODE_DESC: Color = Color::rgb(0x4a_56_66);
const UNREACHABLE_FILL: Color = Color::rgb(0xfd_f0_f0);
const UNREACHABLE_HOVER: Color = Color::rgb(0xfb_e2_e2);
const UNREACHABLE_BORDER: Color = Color::rgb(0xb0_20_20);
const UNREACHABLE_TEXT: Color = Color::rgb(0xb0_20_20);
const EDGE: Color = Color::rgb(0x48_5c_74);
const EDGE_LABEL: Color = Color::rgb(0x28_3e_58);
const EDGE_HOVER: Color = Color::rgb(0x18_5a_c8);
const EDGE_LABEL_HOVER: Color = Color::rgb(0xdc_e9_ff);

#[derive(Debug, Clone)]
pub struct GraphNode {
    pub state: String,
    pub desc: String,
    pub line: u32,
    pub name_span: Span,
    pub unreachable: bool,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy)]
struct LabelSpace {
    min_x: f32,
    max_x: f32,
    center_x: f32,
    y: f32,
    /// Fixed screen wrap width (routed lane edges); `None` uses the available
    /// segment width.
    max_wrap_px: Option<f32>,
}

struct EdgePolyline {
    points: Vec<(f32, f32)>,
    label: Option<LabelSpace>,
}

/// Precomputed channel and lane geometry for one edge. Special edges (back
/// edges, self/same-column edges and cross-band wraps) leave their source
/// through a right-side vertical channel, travel along a dedicated horizontal
/// lane below the source band, and enter their target through a left-side
/// channel. Forward edges inside one band use a direct horizontal line with a
/// short orthogonal jog in the target column gap.
#[derive(Debug, Clone, Copy, Default)]
struct EdgeRouteInfo {
    special: bool,
    exit_x: f32,
    entry_x: f32,
    lane_y: f32,
    jog_x: f32,
    label_min_x: f32,
    label_max_x: f32,
}

/// One resolved record name shown inside an edge label, with its character range in the
/// full label text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphLink {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub kind: RefKind,
    pub key: String,
}

/// A screen-space link rectangle in the prepared graph canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphLinkHit {
    pub rect: Rect,
    pub kind: RefKind,
    pub key: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphEdge {
    pub from: usize,
    pub to: usize,
    /// Plain-language phrase shown on the edge (resolved record names).
    pub label: String,
    /// Raw rule/action source text shown in the hover tooltip.
    pub raw: String,
    /// Record names inside the label that behave like the text editor's reference links.
    pub links: Vec<GraphLink>,
    /// Measured width of the wrapped label lines in logical pixels.
    label_width: i32,
}

#[derive(Debug, Clone, Default)]
pub struct QuestGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub width: f32,
    pub height: f32,
    /// Uniform node width, sized to the widest state name.
    node_width: f32,
    /// The start state (usually `Begin`), kept in view when panning at the
    /// legible zoom.
    root: Option<usize>,
    /// BFS layers in order; each layer holds node indices (declaration order).
    layers: Vec<Vec<usize>>,
    /// Whether each layer is past the reachable layers (given extra gap).
    layer_unreachable: Vec<bool>,
    /// Layer column index for each node.
    node_layers: Vec<usize>,
    /// Number of columns placed in each horizontal band.
    per_band: usize,
    /// Left x of each relative column inside every band (bands are aligned).
    col_xs: Vec<f32>,
    /// Top y and node-row height of each horizontal band.
    band_tops: Vec<f32>,
    band_heights: Vec<f32>,
    /// World-space (exit y, entry y) ports for each edge.
    edge_ports: Vec<(f32, f32)>,
    /// Routing geometry for each edge.
    edge_routes: Vec<EdgeRouteInfo>,
}

impl QuestGraph {
    /// Builds the graph and automatic layered layout from a parsed analysis.
    /// `env` resolves symbolic references to record display names; `measure`
    /// returns the rendered width of a string in logical pixels.
    pub fn build(
        source: &str,
        dialect: Dialect,
        analysis: &Analysis,
        project: Option<&Project>,
        env: Option<&dyn QuestEnv>,
        measure: &dyn Fn(&str) -> i32,
    ) -> Self {
        let ast = analysis.ast();
        let mut nodes = Vec::with_capacity(ast.states.len());
        for state in &ast.states {
            let line = analysis.parsed.line_col(state.name_span.start).line;
            nodes.push(GraphNode {
                state: state.name.clone(),
                desc: state
                    .desc
                    .as_ref()
                    .map(|desc| {
                        desc.value
                            .value
                            .replace(['\r', '\n'], " ")
                            .trim()
                            .to_owned()
                    })
                    .unwrap_or_default(),
                line,
                name_span: state.name_span,
                unreachable: false,
                x: 0.0,
                y: 0.0,
                width: NODE_WIDTH,
                height: NODE_HEIGHT,
            });
        }

        let mut edges: Vec<GraphEdge> = Vec::new();
        for (from, state) in ast.states.iter().enumerate() {
            for target in state_transitions(source, dialect, ast, state, project, env) {
                let Some(to) = ast.state_index(dialect, &target.target) else {
                    continue;
                };
                let label_width = measured_label_width(&target.label, measure);
                let links = attach_links(&target.label, &target.links);
                let edge = GraphEdge {
                    from,
                    to,
                    label: target.label,
                    raw: target.raw,
                    links,
                    label_width,
                };
                if !edges.iter().any(|existing| {
                    existing.from == edge.from
                        && existing.to == edge.to
                        && existing.label == edge.label
                        && existing.raw == edge.raw
                }) {
                    edges.push(edge);
                }
            }
        }

        let reachable = reachable_states(ast, dialect);
        for (index, node) in nodes.iter_mut().enumerate() {
            let key = dialect.state_key(&ast.states[index].name);
            node.unreachable = !reachable.contains(&key);
        }

        // Layered layout: BFS layers from the root, declaration order inside a column.
        let mut layers: Vec<Option<usize>> = vec![None; nodes.len()];
        let root = root_state_index(ast, dialect);
        if let Some(root) = root {
            let mut queue = VecDeque::new();
            layers[root] = Some(0);
            queue.push_back(root);
            while let Some(from) = queue.pop_front() {
                let layer = layers[from].unwrap_or(0);
                for edge in &edges {
                    if edge.from == from && layers[edge.to].is_none() {
                        layers[edge.to] = Some(layer + 1);
                        queue.push_back(edge.to);
                    }
                }
            }
        }
        let max_layer = layers.iter().filter_map(|layer| *layer).max();
        let unreachable_layer = max_layer.map_or(0, |layer| layer + 1);
        let node_layers: Vec<usize> = layers
            .iter()
            .map(|layer| layer.unwrap_or(unreachable_layer))
            .collect();
        let mut columns: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (index, layer) in layers.iter().enumerate() {
            columns
                .entry(layer.unwrap_or(unreachable_layer))
                .or_default()
                .push(index);
        }
        let layer_unreachable = columns
            .keys()
            .map(|layer| max_layer.is_some_and(|max| *layer > max))
            .collect();
        let layer_rows: Vec<Vec<usize>> = columns.into_values().collect();
        let node_width = nodes
            .iter()
            .map(|node| measure(&node.state) as f32 + 18.0)
            .fold(NODE_WIDTH, f32::max)
            .clamp(NODE_WIDTH, MAX_NODE_WIDTH);
        // Size each box to its content. Description lines are measured at the
        // smallest legible zoom so the text also fits when the graph opens
        // scaled to fit.
        let min_zoom_width = (node_width * LEGIBLE_ZOOM - 8.0).max(8.0) as i32;
        for node in &mut nodes {
            let lines = if node.unreachable {
                if node.desc.is_empty() { 1 } else { 2 }
            } else if node.desc.is_empty() {
                0
            } else {
                wrap_measured(&node.desc, min_zoom_width, 2, measure)
                    .len()
                    .clamp(1, 2)
            };
            node.height = match lines {
                0 => NODE_TITLE_HEIGHT,
                1 => NODE_ONE_LINE_HEIGHT,
                _ => NODE_HEIGHT,
            };
        }
        let mut graph = Self {
            nodes,
            edges,
            width: 0.0,
            height: 0.0,
            node_width,
            root,
            layers: layer_rows,
            layer_unreachable,
            node_layers,
            per_band: MAX_COLUMNS_PER_BAND,
            col_xs: Vec::new(),
            band_tops: Vec::new(),
            band_heights: Vec::new(),
            edge_ports: Vec::new(),
            edge_routes: Vec::new(),
        };
        graph.apply_layout();
        graph
    }

    /// Places the BFS layers left to right as columns (wrapping deep quests
    /// into bands of columns), nodes stacked top to bottom inside each column,
    /// with per-boundary gaps sized to the widest edge label crossing them.
    fn apply_layout(&mut self) {
        let columns = self.layers.len();
        let per_band = if columns <= MAX_COLUMNS_PER_BAND {
            columns.max(1)
        } else {
            MAX_COLUMNS_PER_BAND
        };
        self.apply_layout_with_band(per_band);
    }

    fn apply_layout_with_band(&mut self, per_band: usize) {
        if self.nodes.is_empty() {
            self.width = self.node_width + MARGIN * 2.0;
            self.height = NODE_HEIGHT + MARGIN * 2.0;
            return;
        }
        let columns = self.layers.len();
        let per_band = per_band.clamp(1, MAX_COLUMNS_PER_BAND).min(columns.max(1));
        let node_width = self.node_width;
        self.per_band = per_band;
        let band_count = columns.div_ceil(per_band);
        let max_cols = per_band.min(columns);
        let gap_count = max_cols.saturating_sub(1);

        // Classify edges and find the widest forward label crossing each
        // relative column gap.
        let mut is_special = vec![false; self.edges.len()];
        let mut edge_from_layer = vec![0usize; self.edges.len()];
        let mut edge_to_layer = vec![0usize; self.edges.len()];
        let mut forward_label_req = vec![0.0_f32; gap_count];
        let mut band_lane_counts = vec![0usize; band_count];
        for (index, edge) in self.edges.iter().enumerate() {
            let from_layer = self.node_layers.get(edge.from).copied().unwrap_or(0);
            let to_layer = self.node_layers.get(edge.to).copied().unwrap_or(0);
            let special = edge.from == edge.to
                || !(to_layer == from_layer + 1 && from_layer / per_band == to_layer / per_band);
            is_special[index] = special;
            edge_from_layer[index] = from_layer;
            edge_to_layer[index] = to_layer;
            if special {
                let band = from_layer / per_band;
                band_lane_counts[band] += 1;
            } else {
                let from_rel = from_layer % per_band;
                if from_rel < gap_count {
                    let req = edge.label_width as f32 + LABEL_PAD_X * 2.0 + 8.0;
                    forward_label_req[from_rel] = forward_label_req[from_rel].max(req);
                }
            }
        }

        // Band heights and tops depend only on node heights and the number of
        // routing lanes below each band.
        let column_heights: Vec<f32> = (0..columns)
            .map(|layer| {
                let count = self.layers[layer].len();
                if count == 0 {
                    NODE_TITLE_HEIGHT
                } else {
                    self.layers[layer]
                        .iter()
                        .map(|&index| self.nodes[index].height)
                        .sum::<f32>()
                        + count.saturating_sub(1) as f32 * GAP_Y
                }
            })
            .collect();
        let mut band_heights = vec![NODE_TITLE_HEIGHT; band_count];
        for (band, height) in band_heights.iter_mut().enumerate() {
            let first = band * per_band;
            let last = (first + per_band).min(columns);
            *height = column_heights[first..last]
                .iter()
                .copied()
                .fold(NODE_TITLE_HEIGHT, f32::max);
        }
        let mut band_tops = vec![MARGIN; band_count];
        let mut cursor_y = MARGIN;
        let label_half = (LABEL_LINE_HEIGHT as f32 * 2.0 + 2.0) / 2.0;
        for band in 0..band_count {
            band_tops[band] = cursor_y;
            cursor_y += band_heights[band];
            if band + 1 < band_count {
                let lanes = band_lane_counts[band];
                let gap = if lanes > 0 {
                    LANE_FIRST_OFFSET
                        + lanes.saturating_sub(1) as f32 * LANE_SPACING
                        + label_half
                        + LANE_BOTTOM_PAD
                } else {
                    BAND_GAP_Y
                };
                cursor_y += gap;
            }
        }
        let last_band = band_count - 1;
        let last_lanes = band_lane_counts[last_band];
        let last_lane_extent = if last_lanes > 0 {
            LANE_FIRST_OFFSET + last_lanes.saturating_sub(1) as f32 * LANE_SPACING + label_half
        } else {
            0.0
        };
        let total_height =
            band_tops[last_band] + band_heights[last_band] + last_lane_extent + MARGIN;

        // Place node rows top-aligned inside their band.
        for layer in 0..columns {
            let band = layer / per_band;
            let mut y = band_tops[band];
            for &index in &self.layers[layer] {
                let node = &mut self.nodes[index];
                node.y = y;
                node.width = node_width;
                let height = node.height;
                y += height + GAP_Y;
            }
        }

        // Give every edge its own port on the source and target box sides.
        let mut out_counts = vec![0usize; self.nodes.len()];
        let mut in_counts = vec![0usize; self.nodes.len()];
        for edge in &self.edges {
            out_counts[edge.from] += 1;
            in_counts[edge.to] += 1;
        }
        let mut out_seen = vec![0usize; self.nodes.len()];
        let mut in_seen = vec![0usize; self.nodes.len()];
        let mut edge_ports = vec![(0.0_f32, 0.0_f32); self.edges.len()];
        for (index, edge) in self.edges.iter().enumerate() {
            let out_index = out_seen[edge.from];
            out_seen[edge.from] += 1;
            let in_index = in_seen[edge.to];
            in_seen[edge.to] += 1;
            let y1 = port_y(&self.nodes[edge.from], out_index, out_counts[edge.from]);
            let y2 = port_y(&self.nodes[edge.to], in_index, in_counts[edge.to]);
            edge_ports[index] = (y1, y2);
        }

        // One horizontal lane per special edge, stacked below its source band.
        let mut band_lane_slots = vec![0usize; band_count];
        let mut edge_lane_y = vec![0.0_f32; self.edges.len()];
        for index in 0..self.edges.len() {
            if !is_special[index] {
                continue;
            }
            let band = edge_from_layer[index] / per_band;
            let slot = band_lane_slots[band];
            band_lane_slots[band] += 1;
            edge_lane_y[index] = band_tops[band]
                + band_heights[band]
                + LANE_FIRST_OFFSET
                + slot as f32 * LANE_SPACING;
        }

        // Vertical channels within a gap or outer margin can reuse an x slot
        // when their y intervals do not overlap (for example channels in
        // different bands). Channels with overlapping ranges get their own
        // slot, so every edge still has its own visible path.
        let mut exit_inputs: Vec<(usize, f32, f32)> = Vec::new();
        let mut exit_edges: Vec<usize> = Vec::new();
        let mut entry_inputs: Vec<(usize, f32, f32)> = Vec::new();
        let mut entry_edges: Vec<usize> = Vec::new();
        for index in 0..self.edges.len() {
            if !is_special[index] {
                continue;
            }
            let from_rel = edge_from_layer[index] % per_band;
            let to_rel = edge_to_layer[index] % per_band;
            let lane_y = edge_lane_y[index];
            let (y1, y2) = edge_ports[index];
            let exit_container = if from_rel < gap_count {
                from_rel
            } else {
                gap_count
            };
            exit_inputs.push((exit_container, y1.min(lane_y), y1.max(lane_y)));
            exit_edges.push(index);
            let entry_container = if to_rel > 0 && to_rel - 1 < gap_count {
                to_rel - 1
            } else {
                gap_count
            };
            entry_inputs.push((entry_container, y2.min(lane_y), y2.max(lane_y)));
            entry_edges.push(index);
        }
        let (exit_slots_raw, exit_counts) = assign_slots(gap_count + 1, &exit_inputs);
        let (entry_slots_raw, entry_counts) = assign_slots(gap_count + 1, &entry_inputs);
        let mut edge_exit_slots = vec![0usize; self.edges.len()];
        let mut edge_entry_slots = vec![0usize; self.edges.len()];
        for (&edge, &slot) in exit_edges.iter().zip(exit_slots_raw.iter()) {
            edge_exit_slots[edge] = slot;
        }
        for (&edge, &slot) in entry_edges.iter().zip(entry_slots_raw.iter()) {
            edge_entry_slots[edge] = slot;
        }

        let mut forward_inputs: Vec<(usize, f32, f32)> = Vec::new();
        let mut forward_edges: Vec<usize> = Vec::new();
        for index in 0..self.edges.len() {
            if is_special[index] {
                continue;
            }
            let (y1, y2) = edge_ports[index];
            if (y1 - y2).abs() > 0.01 {
                let from_rel = edge_from_layer[index] % per_band;
                if from_rel < gap_count {
                    forward_inputs.push((from_rel, y1.min(y2), y1.max(y2)));
                    forward_edges.push(index);
                }
            }
        }
        let (forward_slots_raw, forward_counts) = assign_slots(gap_count, &forward_inputs);
        let mut edge_forward_slots = vec![0usize; self.edges.len()];
        for (&edge, &slot) in forward_edges.iter().zip(forward_slots_raw.iter()) {
            edge_forward_slots[edge] = slot;
        }

        let gap_reserve = |count: usize| {
            if count == 0 {
                0.0
            } else {
                CHANNEL_EDGE_PAD + count as f32 * CHANNEL_SPACING
            }
        };
        let mut gaps = vec![MIN_GAP_X; gap_count];
        for r in 0..gap_count {
            let left_reserve = gap_reserve(exit_counts.get(r).copied().unwrap_or(0));
            let right_reserve = gap_reserve(entry_counts.get(r).copied().unwrap_or(0))
                + if forward_counts.get(r).copied().unwrap_or(0) > 0 {
                    FORWARD_JOG_GAP + (forward_counts[r].saturating_sub(1)) as f32 * CHANNEL_SPACING
                } else {
                    0.0
                };
            gaps[r] = MIN_GAP_X.max(left_reserve + forward_label_req[r] + right_reserve);
        }
        // The extra gap before an unreachable column keeps that group clear.
        for (r, gap) in gaps.iter_mut().enumerate() {
            for band in 0..band_count {
                let boundary = band * per_band + r;
                if boundary + 1 >= columns {
                    continue;
                }
                let next_unreachable = self
                    .layer_unreachable
                    .get(boundary + 1)
                    .copied()
                    .unwrap_or(false);
                let here_unreachable = self
                    .layer_unreachable
                    .get(boundary)
                    .copied()
                    .unwrap_or(false);
                if next_unreachable && !here_unreachable {
                    *gap += UNREACHABLE_GAP_X;
                }
            }
        }

        let right_outer_count = exit_counts.get(gap_count).copied().unwrap_or(0);
        let left_outer_count = entry_counts.get(gap_count).copied().unwrap_or(0);
        let left_extra = gap_reserve(left_outer_count);
        let right_extra = gap_reserve(right_outer_count);
        let mut col_xs = Vec::with_capacity(max_cols);
        let mut x = MARGIN + left_extra;
        for r in 0..max_cols {
            if r > 0 {
                x += node_width + gaps[r - 1];
            }
            col_xs.push(x);
        }
        let rightmost = col_xs.last().copied().unwrap_or(MARGIN) + node_width;
        let total_width = rightmost + right_extra + MARGIN;

        for layer in 0..columns {
            let rel = layer % per_band;
            let x = col_xs[rel];
            for &index in &self.layers[layer] {
                self.nodes[index].x = x;
            }
        }

        let mut edge_routes = Vec::with_capacity(self.edges.len());
        for index in 0..self.edges.len() {
            let from_layer = edge_from_layer[index];
            let to_layer = edge_to_layer[index];
            let from_rel = from_layer % per_band;
            let to_rel = to_layer % per_band;
            if is_special[index] {
                let exit_x = if from_rel < gap_count {
                    col_xs[from_rel]
                        + node_width
                        + CHANNEL_EDGE_PAD
                        + edge_exit_slots[index] as f32 * CHANNEL_SPACING
                } else {
                    rightmost + CHANNEL_EDGE_PAD + edge_exit_slots[index] as f32 * CHANNEL_SPACING
                };
                let entry_x = if to_rel > 0 && to_rel - 1 < gap_count {
                    col_xs[to_rel]
                        - CHANNEL_EDGE_PAD
                        - edge_entry_slots[index] as f32 * CHANNEL_SPACING
                } else {
                    col_xs[0] - CHANNEL_EDGE_PAD - edge_entry_slots[index] as f32 * CHANNEL_SPACING
                };
                edge_routes.push(EdgeRouteInfo {
                    special: true,
                    exit_x,
                    entry_x,
                    lane_y: edge_lane_y[index],
                    jog_x: 0.0,
                    label_min_x: exit_x.min(entry_x),
                    label_max_x: exit_x.max(entry_x),
                });
            } else {
                let r = from_rel;
                let left_reserve = gap_reserve(exit_counts.get(r).copied().unwrap_or(0));
                let entry_reserve = gap_reserve(entry_counts.get(r).copied().unwrap_or(0));
                let jog_x = col_xs[r + 1]
                    - entry_reserve
                    - FORWARD_JOG_GAP
                    - edge_forward_slots[index] as f32 * CHANNEL_SPACING;
                let (y1, y2) = edge_ports[index];
                let label_min_x = col_xs[r] + node_width + left_reserve;
                let label_max_x = if (y1 - y2).abs() <= 0.01 {
                    col_xs[r + 1] - entry_reserve
                } else {
                    jog_x
                };
                edge_routes.push(EdgeRouteInfo {
                    special: false,
                    exit_x: 0.0,
                    entry_x: 0.0,
                    lane_y: 0.0,
                    jog_x,
                    label_min_x,
                    label_max_x,
                });
            }
        }
        self.col_xs = col_xs;
        self.band_tops = band_tops;
        self.band_heights = band_heights;
        self.edge_ports = edge_ports;
        self.edge_routes = edge_routes;
        self.width = total_width;
        self.height = total_height;
    }

    /// Reflows the graph for an available canvas. It picks the band width
    /// (columns per band) that fits the whole graph at the legible zoom, or
    /// failing that, the widest band that fits the canvas width so the start
    /// state opens at full size and the rest is reachable by panning.
    pub fn layout_for_canvas(&mut self, width: i32, height: i32) {
        if self.nodes.is_empty() {
            return;
        }
        if width <= 0 || height <= 0 {
            self.apply_layout();
            return;
        }
        let avail_w = (width as f32 - FIT_PADDING * 2.0).max(40.0);
        let avail_h = (height as f32 - FIT_PADDING * 2.0).max(40.0);
        let columns = self.layers.len().max(1);
        let max_band = columns.clamp(1, MAX_COLUMNS_PER_BAND);
        let mut best_whole: Option<usize> = None;
        let mut layouts: Vec<(usize, f32, f32)> = Vec::with_capacity(max_band);
        for per_band in 1..=max_band {
            self.apply_layout_with_band(per_band);
            let width = self.width;
            let height = self.height;
            layouts.push((per_band, width, height));
            let fit_zoom = (avail_w / width.max(1.0))
                .min(avail_h / height.max(1.0))
                .min(1.0);
            if fit_zoom >= LEGIBLE_ZOOM {
                // Prefer the widest band that still fits legibly (fewer wrapped
                // bands keeps the left-to-right flow intact).
                best_whole = Some(per_band);
            }
        }
        let chosen = if let Some(whole) = best_whole {
            whole
        } else {
            // The whole graph cannot be shown legibly: pick the layout that
            // needs the fewest screens in its largest dimension so a large
            // graph starts at full legible size without becoming a tall ribbon.
            layouts
                .iter()
                .min_by(|(_, aw, ah), (_, bw, bh)| {
                    let a = (aw / avail_w).max(ah / avail_h);
                    let b = (bw / avail_w).max(bh / avail_h);
                    a.total_cmp(&b)
                        .then_with(|| aw.total_cmp(bw))
                        .then_with(|| ah.total_cmp(bh))
                })
                .map(|(per_band, _, _)| *per_band)
                .unwrap_or(1)
        };
        self.apply_layout_with_band(chosen);
    }

    /// World-space polyline for an edge, plus the horizontal segment its label
    /// sits on. Every segment is orthogonal and special edges have their own
    /// lane and vertical channels so no segment crosses a non-endpoint node.
    fn edge_world_polyline(&self, edge_index: usize) -> EdgePolyline {
        let edge = &self.edges[edge_index];
        let from = &self.nodes[edge.from];
        let to = &self.nodes[edge.to];
        let info = self
            .edge_routes
            .get(edge_index)
            .copied()
            .unwrap_or_default();
        let (y1, y2) = self
            .edge_ports
            .get(edge_index)
            .copied()
            .unwrap_or((from.y + from.height / 2.0, to.y + to.height / 2.0));
        if info.special {
            let points = simplify_points(vec![
                (from.x + from.width, y1),
                (info.exit_x, y1),
                (info.exit_x, info.lane_y),
                (info.entry_x, info.lane_y),
                (info.entry_x, y2),
                (to.x, y2),
            ]);
            let label = LabelSpace {
                min_x: info.label_min_x,
                max_x: info.label_max_x,
                center_x: (info.label_min_x + info.label_max_x) / 2.0,
                y: info.lane_y,
                max_wrap_px: Some(LABEL_MAX_LINE_WIDTH),
            };
            return EdgePolyline {
                points,
                label: Some(label),
            };
        }
        let start = (from.x + from.width, y1);
        let end = (to.x, y2);
        let points = if (y1 - y2).abs() <= 0.01 {
            simplify_points(vec![start, end])
        } else {
            simplify_points(vec![start, (info.jog_x, y1), (info.jog_x, y2), end])
        };
        let label = LabelSpace {
            min_x: info.label_min_x,
            max_x: info.label_max_x.max(info.label_min_x + 1.0),
            center_x: (info.label_min_x + info.label_max_x.max(info.label_min_x + 1.0)) / 2.0,
            y: y1,
            max_wrap_px: None,
        };
        EdgePolyline {
            points,
            label: Some(label),
        }
    }

    fn edge_screen_polyline(&self, pan: (f32, f32), zoom: f32, edge_index: usize) -> Vec<Point> {
        self.edge_world_polyline(edge_index)
            .points
            .into_iter()
            .map(|(x, y)| screen_point(pan, zoom, x, y))
            .collect()
    }

    /// World-space orthogonal route for an edge, for geometry tests.
    #[allow(dead_code)]
    pub(crate) fn edge_world_points(&self, edge_index: usize) -> Vec<(f32, f32)> {
        self.edge_world_polyline(edge_index).points
    }

    /// The edge under a canvas point (within a few pixels), for hover tooltips.
    pub fn edge_at(&self, pan: (f32, f32), zoom: f32, point: Point) -> Option<usize> {
        for index in 0..self.edges.len() {
            self.nodes.get(self.edges[index].from)?;
            let points = self.edge_screen_polyline(pan, zoom, index);
            for pair in points.windows(2) {
                let (ax, ay) = (pair[0].x as f32, pair[0].y as f32);
                let (bx, by) = (pair[1].x as f32, pair[1].y as f32);
                let vx = bx - ax;
                let vy = by - ay;
                let seg_len2 = (vx * vx + vy * vy).max(0.001);
                let t = (((point.x as f32 - ax) * vx + (point.y as f32 - ay) * vy) / seg_len2)
                    .clamp(0.0, 1.0);
                let closest_x = ax + t * vx;
                let closest_y = ay + t * vy;
                let distance = ((point.x as f32 - closest_x).powi(2)
                    + (point.y as f32 - closest_y).powi(2))
                .sqrt();
                if distance <= 6.0 {
                    return Some(index);
                }
            }
        }
        None
    }

    /// Hit-tests a world-space point against the state boxes.
    pub fn node_at(&self, world_x: f32, world_y: f32) -> Option<usize> {
        self.nodes.iter().position(|node| {
            world_x >= node.x
                && world_x <= node.x + node.width
                && world_y >= node.y
                && world_y <= node.y + node.height
        })
    }
}

/// Greedy interval colouring for vertical channels: returns the slot assigned
/// to each input interval `(container, start_y, end_y)` and the number of
/// slots used in each container.
fn assign_slots(
    container_count: usize,
    intervals: &[(usize, f32, f32)],
) -> (Vec<usize>, Vec<usize>) {
    let mut containers: Vec<Vec<Vec<(f32, f32)>>> = vec![Vec::new(); container_count];
    let mut assigned = Vec::with_capacity(intervals.len());
    for &(container, start, end) in intervals {
        let container = container.min(container_count.saturating_sub(1));
        if container_count == 0 {
            assigned.push(0);
            continue;
        }
        let slots = &mut containers[container];
        let mut chosen = None;
        for (slot_index, slot_intervals) in slots.iter().enumerate() {
            let overlaps = slot_intervals
                .iter()
                .any(|&(s, e)| start < e - 0.001 && s < end - 0.001);
            if !overlaps {
                chosen = Some(slot_index);
                break;
            }
        }
        let slot_index = chosen.unwrap_or_else(|| {
            slots.push(Vec::new());
            slots.len() - 1
        });
        slots[slot_index].push((start, end));
        assigned.push(slot_index);
    }
    let counts = containers.iter().map(Vec::len).collect();
    (assigned, counts)
}

fn port_y(node: &GraphNode, index: usize, count: usize) -> f32 {
    let pad = (node.height * 0.2).clamp(5.0, 10.0);
    if count <= 1 {
        return node.y + node.height / 2.0;
    }
    let top = node.y + pad;
    let bottom = (node.y + node.height - pad).max(top);
    top + (bottom - top) * (index as f32) / ((count - 1) as f32)
}

fn simplify_points(points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let original_len = points.len();
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(original_len);
    for point in points {
        let duplicate = out.last().is_some_and(|last| {
            (last.0 - point.0).abs() < 0.001 && (last.1 - point.1).abs() < 0.001
        });
        if !duplicate {
            out.push(point);
        }
    }
    if out.len() < 2 && original_len >= 2 {
        return out;
    }
    out
}

struct Transition {
    target: String,
    label: String,
    raw: String,
    links: Vec<RawLink>,
}

type RawLink = (String, RefKind, String);

/// Finds the display text of every resolved reference argument inside a finished label.
fn attach_links(label: &str, raw_links: &[RawLink]) -> Vec<GraphLink> {
    let mut out = Vec::new();
    let mut search_from = 0usize;
    for (text, kind, key) in raw_links {
        if text.is_empty() {
            continue;
        }
        let found = label
            .get(search_from..)
            .and_then(|rest| rest.find(text).map(|offset| search_from + offset))
            .or_else(|| label.find(text));
        let Some(byte_start) = found else {
            continue;
        };
        let start = label[..byte_start].chars().count();
        let end = start + text.chars().count();
        if end <= start {
            continue;
        }
        if !out
            .iter()
            .any(|link: &GraphLink| link.start == start && link.end == end)
        {
            out.push(GraphLink {
                start,
                end,
                text: text.clone(),
                kind: *kind,
                key: key.clone(),
            });
        }
        search_from = byte_start + text.len();
    }
    out.sort_by_key(|link| link.start);
    out
}

fn collect_call_links(
    call: &Call,
    role: eostudio_quest::CallKind,
    project: Option<&Project>,
    env: Option<&dyn QuestEnv>,
    out: &mut Vec<RawLink>,
) {
    let Some(env) = env else {
        return;
    };
    for (index, arg) in call.args.iter().enumerate() {
        let param = env
            .catalog()
            .entry(role, &call.name)
            .and_then(|entry| entry.param(index))
            .map(|param| param.ty);
        match &arg.value {
            ArgValue::Ref(reference) => {
                let param = param.unwrap_or_else(|| ParamType::from_ref_kind(reference.kind));
                let display = display_ref(reference, param, Some(env));
                out.push((display, reference.kind, reference.key.clone()));
            }
            ArgValue::Int(id) => {
                let Some(param) = param else {
                    continue;
                };
                if !param.is_reference() {
                    continue;
                }
                if let Some(reference) = env.format_ref(param, *id) {
                    let display = display_ref(&reference, param, Some(env));
                    out.push((display, reference.kind, reference.key.clone()));
                } else if param == ParamType::Npc
                    && let Some(project) = project
                    && let Ok(id_u32) = u32::try_from(*id)
                    && let Some(key) = project
                        .lock
                        .table("npcs")
                        .and_then(|lock| lock.key_of(id_u32))
                {
                    let display = resolve_npc_record_id(*id, Some(project), Some(env))
                        .unwrap_or_else(|| key.as_str().to_owned());
                    out.push((display, RefKind::Npc, key.as_str().to_owned()));
                }
            }
            _ => {}
        }
    }
}

fn entry_links(
    entry: &eostudio_quest::Entry,
    project: Option<&Project>,
    env: Option<&dyn QuestEnv>,
) -> Vec<RawLink> {
    let mut out = Vec::new();
    if let Some(condition) = &entry.condition {
        collect_call_links(
            condition,
            eostudio_quest::CallKind::Rule,
            project,
            env,
            &mut out,
        );
    }
    if let RuleAction::Call(call) = &entry.action {
        collect_call_links(
            call,
            eostudio_quest::CallKind::Action,
            project,
            env,
            &mut out,
        );
    }
    out
}

fn span_text(source: &str, span: Span) -> String {
    let start = span.start.min(source.len());
    let end = span.end.min(source.len()).max(start);
    let mut start = start;
    while start > 0 && !source.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = end;
    while end > start && !source.is_char_boundary(end) {
        end -= 1;
    }
    source[start..end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn entry_raw(source: &str, entry: &eostudio_quest::Entry) -> String {
    if let Some(condition) = &entry.condition {
        return span_text(source, condition.span);
    }
    match &entry.action {
        RuleAction::Goto { target, .. } => format!("goto {}", target.value),
        RuleAction::Call(call) => span_text(source, call.span),
    }
}

fn entry_label(
    entry: &eostudio_quest::Entry,
    project: Option<&Project>,
    env: Option<&dyn QuestEnv>,
) -> String {
    if let Some(condition) = &entry.condition {
        return rule_label_with_project(condition, project, env);
    }
    match &entry.action {
        RuleAction::Goto { .. } => "Continue".to_owned(),
        RuleAction::Call(call) => action_label(call, env),
    }
}

/// Short plain-language label for an action that is itself a state transition.
fn action_label(call: &Call, env: Option<&dyn QuestEnv>) -> String {
    match call.name.as_str() {
        "setstate" => "Continue".to_owned(),
        "end" => "End quest".to_owned(),
        "reset" => "Reset quest".to_owned(),
        // etheos src/quest.cpp:470-485: ResetDaily records today's completion
        // and moves the quest to the "done" state.
        "resetdaily" | "donedaily" => "Complete daily".to_owned(),
        _ => raw_call(call, env),
    }
}

fn raw_call(call: &Call, _env: Option<&dyn QuestEnv>) -> String {
    let name = call.display_name();
    let args: Vec<String> = call.args.iter().map(arg_display).collect();
    if args.is_empty() {
        format!("{name}()")
    } else {
        format!("{name}({})", args.join(", "))
    }
}

fn arg_display(arg: &eostudio_quest::Arg) -> String {
    match &arg.value {
        ArgValue::String(value) => format!("\"{}\"", value.value),
        ArgValue::Int(value) => value.to_string(),
        ArgValue::Ref(reference) => reference.text(),
        ArgValue::Bool(value) => value.to_string(),
        ArgValue::Invalid(text) => text.clone(),
    }
}

fn arg(call: &Call, index: usize) -> Option<&eostudio_quest::Arg> {
    call.args.get(index)
}

fn int_arg(call: &Call, index: usize, default: i64) -> i64 {
    match arg(call, index).map(|arg| &arg.value) {
        Some(ArgValue::Int(value)) => *value,
        Some(ArgValue::String(value)) => value.value.trim().parse().unwrap_or(default),
        _ => default,
    }
}

fn optional_int_arg(call: &Call, index: usize) -> Option<i64> {
    match arg(call, index).map(|arg| &arg.value) {
        Some(ArgValue::Int(value)) => Some(*value),
        Some(ArgValue::String(value)) => value.value.trim().parse().ok(),
        _ => None,
    }
}

fn string_arg(call: &Call, index: usize) -> String {
    match arg(call, index).map(|arg| &arg.value) {
        Some(ArgValue::String(value)) => value.value.clone(),
        Some(ArgValue::Int(value)) => value.to_string(),
        Some(ArgValue::Ref(reference)) => reference.key.clone(),
        Some(ArgValue::Bool(value)) => value.to_string(),
        Some(ArgValue::Invalid(text)) => text.clone(),
        None => String::new(),
    }
}

fn display_ref(reference: &SymbolicRef, param: ParamType, env: Option<&dyn QuestEnv>) -> String {
    env.and_then(|env| env.display_name(reference, param))
        .unwrap_or_else(|| reference.key.clone())
}

/// Resolves a typed argument at `index` to a record display name. Symbolic
/// references are looked up in the project; raw numeric ids are converted via
/// the project's id lock when possible. An NPC record id (`npc` parameters,
/// such as KilledNpcs) uses the `npcs` lock, while a quest behaviour id
/// (`npc_behavior` parameters such as TalkedToNpc/AddNpc*) resolves through
/// the NPC's behaviour field.
fn resolve_npc_record_id(
    id: i64,
    project: Option<&Project>,
    env: Option<&dyn QuestEnv>,
) -> Option<String> {
    let project = project?;
    let id = u32::try_from(id).ok()?;
    let lock = project.lock.table("npcs")?;
    let key = lock.key_of(id)?;
    if let Some(env) = env {
        let reference = SymbolicRef::new(RefKind::Npc, key.as_str());
        if let Some(name) = env.display_name(&reference, ParamType::Npc) {
            return Some(name);
        }
    }
    if let Some(record) = project
        .tables
        .get("npcs")
        .and_then(|records| records.get(key))
        && let Some(eostudio_core::record::Value::Str(name)) = record.get("name")
        && !name.trim().is_empty()
    {
        return Some(name.clone());
    }
    Some(key.as_str().to_owned())
}

fn typed_arg(
    call: &Call,
    index: usize,
    param: ParamType,
    project: Option<&Project>,
    env: Option<&dyn QuestEnv>,
) -> Option<String> {
    let value = &arg(call, index)?.value;
    match value {
        ArgValue::Ref(reference) => Some(display_ref(reference, param, env)),
        ArgValue::Int(id) => {
            let resolved = env.and_then(|env| {
                let reference = env.format_ref(param, *id)?;
                env.display_name(&reference, param)
            });
            if resolved.is_none() && param == ParamType::Npc {
                return Some(
                    resolve_npc_record_id(*id, project, env).unwrap_or_else(|| format!("#{id}")),
                );
            }
            Some(resolved.unwrap_or_else(|| format!("#{id}")))
        }
        ArgValue::String(value) => Some(value.value.clone()),
        ArgValue::Bool(value) => Some(value.to_string()),
        ArgValue::Invalid(text) => Some(text.clone()),
    }
}

fn amount_phrase(verb: &str, item: &str, amount: i64) -> String {
    if amount <= 1 {
        format!("{verb} {item}")
    } else {
        format!("{verb} {amount} \u{00d7} {item}")
    }
}

fn count_phrase(amount: i64, singular: &str, plural: &str) -> String {
    if amount == 1 {
        format!("1 {singular}")
    } else {
        format!("{amount} {plural}")
    }
}

fn stat_display_name(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "str" | "base_str" | "adj_str" => "STR".to_owned(),
        "int" | "intl" | "base_int" | "adj_int" => "INT".to_owned(),
        "wis" | "base_wis" | "adj_wis" => "WIS".to_owned(),
        "agi" | "base_agi" | "adj_agi" => "AGI".to_owned(),
        "con" | "base_con" | "adj_con" => "CON".to_owned(),
        "cha" | "base_cha" | "adj_cha" => "CHA".to_owned(),
        "level" => "Level".to_owned(),
        "exp" | "experience" => "EXP".to_owned(),
        "hp" => "HP".to_owned(),
        "tp" => "TP".to_owned(),
        "karma" => "Karma".to_owned(),
        "statpoints" => "Stat points".to_owned(),
        "skillpoints" => "Skill points".to_owned(),
        "class" => "Class".to_owned(),
        "gender" => "Gender".to_owned(),
        "race" => "Race".to_owned(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => other.to_owned(),
            }
        }
    }
}

/// Maps every quest-language rule kind to a short plain-language phrase,
/// resolving `@item:`/`@npc:`/`@map:`/`@class:`/`@spell:` references (and raw
/// numeric ids) through the project; an `@npc:` key resolves as the NPC record
/// id or the quest NPC behaviour id according to the parameter type. The rule semantics are taken from etheos
/// `src/quest.cpp:779-904` (EO+) and eo-verity `server/src/game/Questengine.cpp`
/// (original).
#[allow(dead_code)] // public helper for callers without a project snapshot
pub fn rule_label(call: &Call, env: Option<&dyn QuestEnv>) -> String {
    rule_label_with_project(call, None, env)
}

fn rule_label_with_project(
    call: &Call,
    project: Option<&Project>,
    env: Option<&dyn QuestEnv>,
) -> String {
    let amount = int_arg(call, 1, 1);
    match call.name.as_str() {
        "talkedtonpc" => typed_arg(call, 0, ParamType::NpcBehavior, project, env)
            .map(|npc| format!("Talk to {npc}"))
            .unwrap_or_else(|| raw_call(call, env)),
        "inputnpc" => format!("Choose answer {}", int_arg(call, 0, 0)),
        "gotitems" => typed_arg(call, 0, ParamType::Item, project, env)
            .map(|item| amount_phrase("Have", &item, amount))
            .unwrap_or_else(|| raw_call(call, env)),
        "lostitems" => typed_arg(call, 0, ParamType::Item, project, env)
            .map(|item| amount_phrase("Lose", &item, amount))
            .unwrap_or_else(|| raw_call(call, env)),
        "die" => "Die".to_owned(),
        "disconnect" => "Disconnect".to_owned(),
        "timeelapsed" => {
            let seconds = int_arg(call, 0, 0);
            format!("After {}", count_phrase(seconds, "second", "seconds"))
        }
        "killednpcs" => typed_arg(call, 0, ParamType::Npc, project, env)
            .map(|npc| amount_phrase("Kill", &npc, amount))
            .unwrap_or_else(|| raw_call(call, env)),
        "killedplayers" => {
            let players = int_arg(call, 0, 1);
            format!("Kill {}", count_phrase(players, "player", "players"))
        }
        "entercoord" => {
            let map = typed_arg(call, 0, ParamType::Map, project, env)
                .unwrap_or_else(|| format!("#{}", int_arg(call, 0, 0)));
            format!(
                "Enter {map} at ({}, {})",
                int_arg(call, 1, 0),
                int_arg(call, 2, 0)
            )
        }
        "entermap" => {
            let map = typed_arg(call, 0, ParamType::Map, project, env)
                .unwrap_or_else(|| format!("#{}", int_arg(call, 0, 0)));
            format!("Enter {map}")
        }
        "leavemap" => {
            let map = typed_arg(call, 0, ParamType::Map, project, env)
                .unwrap_or_else(|| format!("#{}", int_arg(call, 0, 0)));
            format!("Leave {map}")
        }
        "always" => "Always".to_owned(),
        "donedaily" => {
            let count = int_arg(call, 0, 1);
            if count <= 1 {
                "Complete once today".to_owned()
            } else {
                format!("Complete {count} times today")
            }
        }
        "leavecoord" => {
            let map = typed_arg(call, 0, ParamType::Map, project, env)
                .unwrap_or_else(|| format!("#{}", int_arg(call, 0, 0)));
            format!(
                "Leave {map} at ({}, {})",
                int_arg(call, 1, 0),
                int_arg(call, 2, 0)
            )
        }
        "useditem" => typed_arg(call, 0, ParamType::Item, project, env)
            .map(|item| amount_phrase("Use", &item, amount))
            .unwrap_or_else(|| raw_call(call, env)),
        "isgender" => match int_arg(call, 0, 0) {
            0 => "Be female".to_owned(),
            1 => "Be male".to_owned(),
            value => format!("Be gender {value}"),
        },
        "isclass" => typed_arg(call, 0, ParamType::Class, project, env)
            .map(|class| format!("Be {class}"))
            .unwrap_or_else(|| raw_call(call, env)),
        "israce" => format!("Be race {}", int_arg(call, 0, 0)),
        "iswearing" => typed_arg(call, 0, ParamType::Item, project, env)
            .map(|item| format!("Wear {item}"))
            .unwrap_or_else(|| raw_call(call, env)),
        "gotspell" => {
            let spell = typed_arg(call, 0, ParamType::Spell, project, env)
                .unwrap_or_else(|| format!("#{}", int_arg(call, 0, 0)));
            match optional_int_arg(call, 1) {
                Some(level) => format!("Know {spell} at level {level}+"),
                None => format!("Know {spell}"),
            }
        }
        "lostspell" => typed_arg(call, 0, ParamType::Spell, project, env)
            .map(|spell| format!("Don't know {spell}"))
            .unwrap_or_else(|| raw_call(call, env)),
        "usedspell" => typed_arg(call, 0, ParamType::Spell, project, env)
            .map(|spell| amount_phrase("Cast", &spell, amount))
            .unwrap_or_else(|| raw_call(call, env)),
        "citizenof" => format!("Be citizen of {}", string_arg(call, 0)),
        "rolled" => match optional_int_arg(call, 1) {
            Some(max) => format!("Roll {} to {max}", int_arg(call, 0, 0)),
            None => format!("Roll {}", int_arg(call, 0, 0)),
        },
        "statis" => format!(
            "{} is {}",
            stat_display_name(&string_arg(call, 0)),
            int_arg(call, 1, 0)
        ),
        "statnot" => format!(
            "{} is not {}",
            stat_display_name(&string_arg(call, 0)),
            int_arg(call, 1, 0)
        ),
        "statgreater" => format!(
            "{} > {}",
            stat_display_name(&string_arg(call, 0)),
            int_arg(call, 1, 0)
        ),
        "statless" => format!(
            "{} < {}",
            stat_display_name(&string_arg(call, 0)),
            int_arg(call, 1, 0)
        ),
        "statbetween" => format!(
            "{} between {} and {}",
            stat_display_name(&string_arg(call, 0)),
            int_arg(call, 1, 0),
            int_arg(call, 2, 0)
        ),
        "statrpn" => format!("Formula: {}", string_arg(call, 0)),
        "equippeditem" => typed_arg(call, 0, ParamType::Item, project, env)
            .map(|item| format!("Equip {item}"))
            .unwrap_or_else(|| raw_call(call, env)),
        "unequippeditem" => typed_arg(call, 0, ParamType::Item, project, env)
            .map(|item| format!("Unequip {item}"))
            .unwrap_or_else(|| raw_call(call, env)),
        _ => raw_call(call, env),
    }
}

fn state_transitions(
    source: &str,
    dialect: Dialect,
    ast: &Quest,
    state: &State,
    project: Option<&Project>,
    env: Option<&dyn QuestEnv>,
) -> Vec<Transition> {
    let mut out = Vec::new();
    for entry in &state.entries {
        let label = entry_label(entry, project, env);
        let raw = entry_raw(source, entry);
        let links = entry_links(entry, project, env);
        match &entry.action {
            RuleAction::Goto { target, .. } => out.push(Transition {
                target: target.value.clone(),
                label: label.clone(),
                raw: raw.clone(),
                links: links.clone(),
            }),
            RuleAction::Call(call) => match call.name.as_str() {
                "setstate" => {
                    if let Some(ArgValue::String(target)) = call.args.first().map(|a| &a.value) {
                        out.push(Transition {
                            target: target.value.clone(),
                            label: label.clone(),
                            raw: raw.clone(),
                            links: links.clone(),
                        });
                    }
                }
                "end" => {
                    if let Some(target) = declared_state(ast, dialect, "end") {
                        out.push(Transition {
                            target,
                            label: label.clone(),
                            raw: raw.clone(),
                            links: links.clone(),
                        });
                    }
                }
                "reset" | "resetdaily" | "donedaily" => {
                    if let Some(target) = declared_state(ast, dialect, "done") {
                        out.push(Transition {
                            target,
                            label: label.clone(),
                            raw: raw.clone(),
                            links: links.clone(),
                        });
                    }
                }
                _ => {}
            },
        }
    }
    out
}

fn declared_state(ast: &Quest, dialect: Dialect, name: &str) -> Option<String> {
    ast.state(dialect, name).map(|state| state.name.clone())
}

fn root_state_index(ast: &Quest, dialect: Dialect) -> Option<usize> {
    if ast.states.is_empty() {
        return None;
    }
    ast.state_index(dialect, "begin").or(Some(0))
}

fn reachable_states(ast: &Quest, dialect: Dialect) -> BTreeSet<String> {
    let mut reachable = BTreeSet::new();
    let Some(root) = root_state_index(ast, dialect) else {
        return reachable;
    };
    let root_key = dialect.state_key(&ast.states[root].name);
    let mut queue = VecDeque::new();
    reachable.insert(root_key.clone());
    queue.push_back(root_key);
    while let Some(key) = queue.pop_front() {
        let Some(state) = ast
            .states
            .iter()
            .find(|state| dialect.state_key(&state.name) == key)
        else {
            continue;
        };
        let mut targets: Vec<String> = state
            .state_refs()
            .into_iter()
            .map(|state_ref| state_ref.name)
            .collect();
        for entry in &state.entries {
            for call in entry.calls() {
                match call.name.as_str() {
                    "end" => targets.push("end".to_owned()),
                    "reset" | "resetdaily" | "donedaily" => targets.push("done".to_owned()),
                    _ => {}
                }
            }
        }
        for target in targets {
            let target_key = dialect.state_key(&target);
            if ast.state_index(dialect, &target).is_none() {
                continue;
            }
            if reachable.insert(target_key.clone()) {
                queue.push_back(target_key);
            }
        }
    }
    reachable
}

fn screen_point(pan: (f32, f32), zoom: f32, x: f32, y: f32) -> Point {
    Point::new(
        (pan.0 + x * zoom).round() as i32,
        (pan.1 + y * zoom).round() as i32,
    )
}

fn truncate_measured(text: &str, max_width: i32, measure: &dyn Fn(&str) -> i32) -> String {
    if measure(text) <= max_width {
        return text.to_owned();
    }
    let max_width = max_width.max(1);
    let ellipsis = "\u{2026}";
    let ellipsis_width = measure(ellipsis);
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        if measure(&candidate) + ellipsis_width > max_width {
            break;
        }
        out = candidate;
    }
    if out.is_empty() {
        if ellipsis_width <= max_width {
            return ellipsis.to_owned();
        }
        return String::new();
    }
    out.push('\u{2026}');
    out
}

/// Wraps `text` to at most `max_lines` lines within `max_width` measured
/// logical pixels. Words are never split; an ellipsis at a word boundary is
/// added only when the full text genuinely does not fit. A single over-long
/// word is the only case truncated inside the word.
fn wrap_measured(
    text: &str,
    max_width: i32,
    max_lines: usize,
    measure: &dyn Fn(&str) -> i32,
) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let max_width = max_width.max(8);
    let max_lines = max_lines.max(1);
    let joined = words.join(" ");
    if measure(&joined) <= max_width {
        return vec![joined];
    }
    if max_lines == 1 {
        let mut line = String::new();
        let mut used = 0;
        for (index, word) in words.iter().enumerate() {
            let candidate = if line.is_empty() {
                (*word).to_owned()
            } else {
                format!("{line} {word}")
            };
            let has_more = index + 1 < words.len();
            let width = if has_more {
                measure(&format!("{candidate}\u{2026}"))
            } else {
                measure(&candidate)
            };
            if width <= max_width {
                line = candidate;
                used = index + 1;
            } else {
                break;
            }
        }
        if line.is_empty() {
            return vec![truncate_measured(words[0], max_width, measure)];
        }
        if used < words.len() {
            line.push('\u{2026}');
        }
        return vec![line];
    }
    // Prefer a balanced split that keeps every word.
    let mut best: Option<(i32, usize)> = None;
    for split in 1..words.len() {
        let first = measure(&words[..split].join(" "));
        let second = measure(&words[split..].join(" "));
        if first <= max_width
            && second <= max_width
            && best.is_none_or(|(score, _)| first.max(second) < score)
        {
            best = Some((first.max(second), split));
        }
    }
    if let Some((_, pick)) = best {
        return vec![words[..pick].join(" "), words[pick..].join(" ")];
    }
    // Overflow: fill greedily and put the ellipsis at the last word boundary.
    let mut lines = Vec::new();
    let mut index = 0;
    while index < words.len() && lines.len() < max_lines {
        let last = lines.len() + 1 == max_lines;
        if last {
            let remaining = &words[index..];
            let mut count = 0;
            while count < remaining.len() {
                let candidate = remaining[..=count].join(" ");
                let has_more = index + count + 1 < words.len();
                let width = if has_more {
                    measure(&format!("{candidate}\u{2026}"))
                } else {
                    measure(&candidate)
                };
                if width <= max_width {
                    count += 1;
                } else {
                    break;
                }
            }
            if count == 0 {
                lines.push(truncate_measured(remaining[0], max_width, measure));
                return lines;
            }
            let mut line = remaining[..count].join(" ");
            if index + count < words.len() {
                line.push('\u{2026}');
            }
            lines.push(line);
            return lines;
        }
        let mut count = 0;
        while index + count < words.len() {
            let candidate = words[index..=index + count].join(" ");
            if measure(&candidate) <= max_width {
                count += 1;
            } else {
                break;
            }
        }
        if count == 0 {
            lines.push(truncate_measured(words[index], max_width, measure));
            index += 1;
        } else {
            lines.push(words[index..index + count].join(" "));
            index += count;
        }
    }
    lines.truncate(max_lines);
    lines
}

/// Wraps a label measured with the UI font into at most two lines and returns
/// the widest line's pixel width (used to size layer gaps).
fn measured_label_width(text: &str, measure: &dyn Fn(&str) -> i32) -> i32 {
    let lines = wrap_measured(text, LABEL_MAX_LINE_WIDTH as i32, 2, measure);
    lines
        .iter()
        .map(|line| measure(line))
        .max()
        .unwrap_or(1)
        .max(1)
}

fn draw_line_segment(drawing: &mut Drawing, from: Point, to: Point, color: Color, thick: bool) {
    if !thick {
        drawing.line(from, to, color);
        return;
    }
    let dx = (to.x - from.x) as f32;
    let dy = (to.y - from.y) as f32;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let nx = (-dy / len).round() as i32;
    let ny = (dx / len).round() as i32;
    for offset in [-1, 0, 1] {
        let ox = nx * offset;
        let oy = ny * offset;
        drawing.line(
            Point::new(from.x + ox, from.y + oy),
            Point::new(to.x + ox, to.y + oy),
            color,
        );
    }
}

struct EdgeShape {
    points: Vec<Point>,
}

struct EdgePaint {
    shape: EdgeShape,
    highlighted: bool,
}

pub(crate) struct LabelPaint {
    #[allow(dead_code)] // read by quest graph geometry tests
    pub(crate) edge: usize,
    pub(crate) rect: Rect,
    pub(crate) lines: Vec<String>,
    pub(crate) highlighted: bool,
}

struct NodePaint {
    rect: Rect,
    fill: Color,
    border: Color,
    selected: bool,
    pad: i32,
    title: String,
    title_bold: bool,
    lines: Vec<(i32, String, Color)>,
}

/// Screen-space layout of the whole graph, measured with the real UI font
/// before painting (Canvas drawing itself has no font measurement API).
pub struct PreparedGraph {
    empty: bool,
    edges: Vec<EdgePaint>,
    pub(crate) labels: Vec<LabelPaint>,
    /// Screen-space reference links in the edge labels.
    pub(crate) links: Vec<GraphLinkHit>,
    nodes: Vec<NodePaint>,
}

/// Measures and places every node line and edge label for the current pan,
/// zoom and hover state. `measure(text, bold)` returns the rendered text width
/// in logical pixels.
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    graph: &QuestGraph,
    pan: (f32, f32),
    zoom: f32,
    selected: Option<usize>,
    hover: Option<usize>,
    hover_edge: Option<usize>,
    canvas_size: (i32, i32),
    measure: &dyn Fn(&str, bool) -> i32,
) -> PreparedGraph {
    let (canvas_width, canvas_height) = canvas_size;
    if graph.nodes.is_empty() {
        return PreparedGraph {
            empty: true,
            edges: Vec::new(),
            labels: Vec::new(),
            links: Vec::new(),
            nodes: Vec::new(),
        };
    }
    let node_rect = |node: &GraphNode| -> Rect {
        let x = pan.0 + node.x * zoom;
        let y = pan.1 + node.y * zoom;
        Rect::new(
            x.round() as i32,
            y.round() as i32,
            (node.width * zoom).round() as i32,
            (node.height * zoom).round() as i32,
        )
    };
    let node_rects: Vec<Rect> = graph.nodes.iter().map(node_rect).collect();
    let regular = |text: &str| measure(text, false);

    let mut edge_shapes: Vec<EdgeShape> = Vec::with_capacity(graph.edges.len());
    let mut labels: Vec<(usize, String, Option<LabelSpace>)> = Vec::new();
    for (index, edge) in graph.edges.iter().enumerate() {
        let route = graph.edge_world_polyline(index);
        let points: Vec<Point> = route
            .points
            .iter()
            .map(|(x, y)| screen_point(pan, zoom, *x, *y))
            .collect();
        let label_space = route.label;
        edge_shapes.push(EdgeShape { points });
        labels.push((index, edge.label.clone(), label_space));
    }

    let mut nodes = Vec::with_capacity(graph.nodes.len());
    for (index, node) in graph.nodes.iter().enumerate() {
        let rect = node_rects[index];
        let fill = if node.unreachable {
            if hover == Some(index) || selected == Some(index) {
                UNREACHABLE_HOVER
            } else {
                UNREACHABLE_FILL
            }
        } else if selected == Some(index) {
            NODE_SELECTED
        } else if hover == Some(index) {
            NODE_HOVER
        } else {
            NODE_FILL
        };
        let border = if node.unreachable {
            UNREACHABLE_BORDER
        } else {
            NODE_BORDER
        };
        let pad = ((4.0 * zoom).round().max(1.0)) as i32;
        let inner = (rect.width - pad * 2).max(8);
        let title_bold = measure(&node.state, true) <= inner;
        let title = if measure(&node.state, title_bold) <= inner {
            node.state.clone()
        } else {
            truncate_measured(&node.state, inner, &regular)
        };
        let mut lines = Vec::new();
        let two_lines = rect.height >= 40;
        let one_line = rect.height >= 27;
        if node.unreachable {
            if two_lines && !node.desc.is_empty() {
                let desc = wrap_measured(&node.desc, inner, 1, &regular);
                if let Some(line) = desc.first() {
                    lines.push((14, line.clone(), NODE_DESC));
                }
                lines.push((27, "unreachable".to_owned(), UNREACHABLE_TEXT));
            } else if one_line {
                lines.push((14, "unreachable".to_owned(), UNREACHABLE_TEXT));
            }
        } else {
            let max_desc_lines = if two_lines {
                2
            } else if one_line {
                1
            } else {
                0
            };
            if max_desc_lines > 0 && !node.desc.is_empty() {
                for (line_index, line) in wrap_measured(&node.desc, inner, max_desc_lines, &regular)
                    .iter()
                    .enumerate()
                {
                    lines.push((14 + line_index as i32 * 13, line.clone(), NODE_DESC));
                }
            }
        }
        nodes.push(NodePaint {
            rect,
            fill,
            border,
            selected: selected == Some(index),
            pad,
            title,
            title_bold,
            lines,
        });
    }

    let max_x = if canvas_width > 1 {
        canvas_width - 2
    } else {
        i32::MAX / 2
    };
    let max_y = if canvas_height > 1 {
        canvas_height - 2
    } else {
        i32::MAX / 2
    };
    let mut placed_labels: Vec<Rect> = Vec::new();
    let collides = |rect: Rect, placed: &[Rect]| {
        rect.x < 2
            || rect.y < 2
            || rect.right() > max_x
            || rect.bottom() > max_y
            || placed.iter().any(|other| rects_overlap(rect, *other))
            || node_rects.iter().any(|other| rects_overlap(rect, *other))
    };
    let mut label_paints = Vec::new();
    let mut link_paints = Vec::new();
    for (edge_index, label, space) in labels {
        if zoom < 0.18 {
            continue;
        }
        let Some(space) = space else {
            continue;
        };
        let left = (pan.0 + space.min_x * zoom).round() as i32;
        let right = (pan.0 + space.max_x * zoom).round() as i32;
        let preferred_center = (pan.0 + space.center_x * zoom).round() as i32;
        let anchor_y = (pan.1 + space.y * zoom).round() as i32;
        let gap_width = (right - left).max(8);
        let wrap_width = match space.max_wrap_px {
            Some(px) => (px as i32).min(gap_width.saturating_sub(LABEL_PAD_X as i32).max(8)),
            None => gap_width.saturating_sub(LABEL_PAD_X as i32).max(8),
        };
        let lines = wrap_measured(&label, wrap_width, 2, &regular);
        if lines.is_empty() {
            continue;
        }
        let text_width = lines
            .iter()
            .map(|line| measure(line, false))
            .max()
            .unwrap_or(1)
            .max(1);
        let rect_width = text_width + LABEL_PAD_X as i32;
        let height = lines.len() as i32 * LABEL_LINE_HEIGHT + 2;
        let fits = rect_width <= right - left;
        let base_x = if fits {
            (preferred_center - rect_width / 2).clamp(left, right - rect_width)
        } else {
            preferred_center - rect_width / 2
        };
        let base_y = anchor_y - height / 2;
        // Labels whose anchor is off the canvas belong to another part of the
        // graph and appear when the user pans there.
        let view_w = if canvas_width > 1 {
            canvas_width
        } else {
            max_x
        };
        if anchor_y < -height - 8
            || anchor_y > canvas_height + height + 8
            || preferred_center < -(rect_width + 16)
            || preferred_center > view_w + rect_width + 16
        {
            continue;
        }
        let mut dx_steps: Vec<i32> = vec![0];
        if fits {
            let mut step = 4;
            let max_dx = canvas_width.max(160);
            while step <= max_dx {
                dx_steps.push(step);
                dx_steps.push(-step);
                step += 4;
            }
        }
        let half = ((height - 1) / 2).max(1);
        let mut dy_steps: Vec<i32> = vec![0];
        let mut step = 2;
        while step <= half {
            dy_steps.push(step);
            dy_steps.push(-step);
            step += 2;
        }
        let mut chosen: Option<Rect> = None;
        for dy in dy_steps {
            for &dx in &dx_steps {
                let x = if fits {
                    (base_x + dx).clamp(left, right - rect_width)
                } else {
                    base_x + dx
                };
                let rect = Rect::new(x, base_y + dy, rect_width, height);
                if !collides(rect, &placed_labels) {
                    chosen = Some(rect);
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        let Some(rect) = chosen else {
            // Keep the label attached to its own edge; if the visible part of
            // its segment is too crowded, skip it rather than flinging it to a
            // random spot on the canvas.
            continue;
        };
        placed_labels.push(rect);
        label_paints.push(LabelPaint {
            edge: edge_index,
            rect,
            lines: lines.clone(),
            highlighted: hover_edge == Some(edge_index),
        });
        for link in &graph.edges[edge_index].links {
            for (line_index, line) in lines.iter().enumerate() {
                let Some(byte) = line.find(&link.text) else {
                    continue;
                };
                let prefix_width = measure(&line[..byte], false);
                let width = measure(&link.text, false).max(1);
                let x = rect.x + 2 + prefix_width;
                let y = rect.y + 1 + line_index as i32 * LABEL_LINE_HEIGHT;
                link_paints.push(GraphLinkHit {
                    rect: Rect::new(x, y, width, LABEL_LINE_HEIGHT),
                    kind: link.kind,
                    key: link.key.clone(),
                    text: link.text.clone(),
                });
            }
        }
    }

    PreparedGraph {
        empty: false,
        edges: edge_shapes
            .into_iter()
            .enumerate()
            .map(|(index, shape)| EdgePaint {
                shape,
                highlighted: hover_edge == Some(index),
            })
            .collect(),
        labels: label_paints,
        links: link_paints,
        nodes,
    }
}

/// Paints a graph previously laid out with [`prepare`].
pub fn draw_prepared(drawing: &mut Drawing, paint: &PreparedGraph) {
    if paint.empty {
        drawing.text(Point::new(12, 12), "This quest has no states.", NODE_DESC);
        return;
    }
    let draw_shape = |drawing: &mut Drawing, shape: &EdgeShape, color: Color, thick: bool| {
        let points = &shape.points;
        for (segment_index, pair) in points.windows(2).enumerate() {
            let start = pair[0];
            let end = pair[1];
            if segment_index + 1 == points.len() - 1 {
                let ex = end.x - start.x;
                let ey = end.y - start.y;
                let elen = ((ex * ex + ey * ey) as f32).sqrt().max(1.0);
                let arrow = 8.0_f32;
                let base = Point::new(
                    (end.x as f32 - ex as f32 / elen * arrow).round() as i32,
                    (end.y as f32 - ey as f32 / elen * arrow).round() as i32,
                );
                draw_line_segment(drawing, start, base, color, thick);
                arrow_head(drawing, base, end, color);
            } else {
                draw_line_segment(drawing, start, end, color, thick);
            }
        }
    };
    for edge in &paint.edges {
        if !edge.highlighted {
            draw_shape(drawing, &edge.shape, EDGE, false);
        }
    }
    for edge in &paint.edges {
        if edge.highlighted {
            draw_shape(drawing, &edge.shape, EDGE_HOVER, true);
        }
    }
    for node in &paint.nodes {
        drawing.fill_rect(node.rect, node.fill);
        drawing.frame_rect(node.rect, node.border);
        if node.selected {
            drawing.frame_rect(
                Rect::new(
                    node.rect.x + 1,
                    node.rect.y + 1,
                    node.rect.width - 2,
                    node.rect.height - 2,
                ),
                NODE_BORDER,
            );
        }
        drawing.push_clip(node.rect);
        if node.title_bold {
            drawing.bold_text(
                Point::new(node.rect.x + node.pad, node.rect.y + 2),
                node.title.clone(),
                NODE_TITLE,
            );
        } else {
            drawing.text(
                Point::new(node.rect.x + node.pad, node.rect.y + 2),
                node.title.clone(),
                NODE_TITLE,
            );
        }
        for (offset, line, color) in &node.lines {
            drawing.text(
                Point::new(node.rect.x + node.pad, node.rect.y + *offset),
                line.clone(),
                *color,
            );
        }
        drawing.pop_clip();
    }
    for label in &paint.labels {
        drawing.fill_rect(
            label.rect,
            if label.highlighted {
                EDGE_LABEL_HOVER
            } else {
                BACKGROUND
            },
        );
        if label.highlighted {
            drawing.frame_rect(label.rect, EDGE_HOVER);
        }
        for (line_index, line) in label.lines.iter().enumerate() {
            drawing.text(
                Point::new(
                    label.rect.x + 2,
                    label.rect.y + 1 + line_index as i32 * LABEL_LINE_HEIGHT,
                ),
                line.clone(),
                if label.highlighted {
                    EDGE_HOVER
                } else {
                    EDGE_LABEL
                },
            );
        }
    }
    for link in &paint.links {
        let y = link
            .rect
            .bottom()
            .saturating_sub(1)
            .min(link.rect.y + link.rect.height);
        let color = if link.rect.x >= 0 {
            EDGE_HOVER
        } else {
            EDGE_LABEL
        };
        drawing.line(
            Point::new(link.rect.x, y),
            Point::new(link.rect.right(), y),
            color,
        );
    }
}

/// Draws the graph in canvas logical pixels. `pan` and `zoom` map world
/// coordinates to the canvas. Kept for callers without a UI measurement
/// source; the app measures text with [`prepare`] and [`draw_prepared`].
#[allow(dead_code, clippy::too_many_arguments)]
pub fn draw(
    drawing: &mut Drawing,
    graph: &QuestGraph,
    pan: (f32, f32),
    zoom: f32,
    selected: Option<usize>,
    hover: Option<usize>,
    hover_edge: Option<usize>,
    canvas_size: (i32, i32),
) {
    let approx = |text: &str, bold: bool| -> i32 {
        (text.chars().count() as f32 * if bold { 6.5 } else { 5.2 }).ceil() as i32
    };
    let paint = prepare(
        graph,
        pan,
        zoom,
        selected,
        hover,
        hover_edge,
        canvas_size,
        &approx,
    );
    draw_prepared(drawing, &paint);
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn arrow_head(drawing: &mut Drawing, from: Point, to: Point, color: Color) {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = ((dx * dx + dy * dy) as f32).sqrt().max(1.0);
    let ux = dx as f32 / len;
    let uy = dy as f32 / len;
    let side = 6.5_f32;
    let back = 12.5_f32;
    let bx = to.x as f32 - ux * back;
    let by = to.y as f32 - uy * back;
    let left = Point::new(
        (bx + uy * side).round() as i32,
        (by - ux * side).round() as i32,
    );
    let right = Point::new(
        (bx - uy * side).round() as i32,
        (by + ux * side).round() as i32,
    );
    drawing.line(left, to, color).line(right, to, color);
}

/// Fits the graph inside a canvas of `width` x `height`, returning `(pan, zoom)`.
pub fn fit_view(graph: &QuestGraph, width: i32, height: i32) -> ((f32, f32), f32) {
    let w = width.max(80) as f32;
    let h = height.max(60) as f32;
    let avail_w = (w - FIT_PADDING * 2.0).max(40.0);
    let avail_h = (h - FIT_PADDING * 2.0).max(40.0);
    let zoom = (avail_w / graph.width.max(1.0))
        .min(avail_h / graph.height.max(1.0))
        .clamp(MIN_ZOOM, 1.0);
    let pan = (
        (w - graph.width * zoom) / 2.0,
        (h - graph.height * zoom) / 2.0,
    );
    (pan, zoom)
}

/// The opening view for a graph in a canvas: fits the whole graph when it is
/// readable at [`LEGIBLE_ZOOM`]; otherwise opens at that legible zoom with the
/// start state in view (the user pans for the rest).
pub fn initial_view(graph: &QuestGraph, width: i32, height: i32) -> ((f32, f32), f32) {
    let (pan, zoom) = fit_view(graph, width, height);
    if zoom >= LEGIBLE_ZOOM {
        return (pan, zoom);
    }
    let w = width.max(80) as f32;
    let h = height.max(60) as f32;
    // At full scale, if the graph is too wide for the view but still readable
    // when its width is fitted, shrink just enough to keep every column of the
    // top row visible with a margin; otherwise open at full size and pan.
    let width_fit = ((w - VIEW_MARGIN * 2.0) / graph.width.max(1.0)).min(FALLBACK_ZOOM);
    let zoom = if graph.width * FALLBACK_ZOOM <= w - VIEW_MARGIN * 2.0 || width_fit < LEGIBLE_ZOOM {
        FALLBACK_ZOOM
    } else {
        width_fit
    };
    let root = graph
        .root
        .and_then(|index| graph.nodes.get(index))
        .or_else(|| graph.nodes.first());
    let fits_width = graph.width * zoom <= w - VIEW_MARGIN * 2.0;
    let fits_height = graph.height * zoom <= h - VIEW_MARGIN * 2.0;
    let min_x = graph
        .nodes
        .iter()
        .map(|node| node.x)
        .fold(f32::INFINITY, f32::min);
    let min_y = graph
        .nodes
        .iter()
        .map(|node| node.y)
        .fold(f32::INFINITY, f32::min);
    let mut pan_x = if fits_width {
        (w - graph.width * zoom) / 2.0
    } else {
        VIEW_MARGIN - min_x * zoom
    };
    let mut pan_y = if fits_height {
        (h - graph.height * zoom) / 2.0
    } else {
        VIEW_MARGIN - min_y * zoom
    };
    // When the graph is larger than the view, start at the top-left with the
    // full top row of titles inside the margin and keep the start state fully
    // visible (the root is top-aligned in the first band, so this normally
    // already holds; nudge only if it does not).
    if let Some(root) = root {
        let root_left = pan_x + root.x * zoom;
        let root_top = pan_y + root.y * zoom;
        let root_right = root_left + root.width * zoom;
        let root_bottom = root_top + root.height * zoom;
        if root_left < VIEW_MARGIN {
            pan_x = VIEW_MARGIN - root.x * zoom;
        } else if root_right > w - VIEW_MARGIN {
            pan_x = w - VIEW_MARGIN - (root.x + root.width) * zoom;
        }
        if root_top < VIEW_MARGIN {
            pan_y = VIEW_MARGIN - root.y * zoom;
        } else if root_bottom > h - VIEW_MARGIN {
            pan_y = h - VIEW_MARGIN - (root.y + root.height) * zoom;
        }
    }
    ((pan_x, pan_y), zoom)
}

/// Converts a canvas point to graph world coordinates.
pub fn world_at(pan: (f32, f32), zoom: f32, point: Point) -> (f32, f32) {
    (
        (point.x as f32 - pan.0) / zoom.max(0.01),
        (point.y as f32 - pan.1) / zoom.max(0.01),
    )
}

/// Zooms around `anchor` (canvas pixels), keeping the world point under it fixed.
pub fn zoom_around(pan: (f32, f32), zoom: f32, anchor: Point, factor: f32) -> ((f32, f32), f32) {
    let new_zoom = (zoom * factor).clamp(MIN_ZOOM, 3.0);
    let ax = anchor.x as f32;
    let ay = anchor.y as f32;
    let pan = (
        ax - (ax - pan.0) * (new_zoom / zoom.max(0.01)),
        ay - (ay - pan.1) * (new_zoom / zoom.max(0.01)),
    );
    (pan, new_zoom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_quest::{Catalog, RefCandidate, analyze, parse};

    struct MockEnv {
        catalog: Catalog,
    }

    impl MockEnv {
        fn new() -> Self {
            Self {
                catalog: Catalog::default_catalog(),
            }
        }
    }

    impl QuestEnv for MockEnv {
        fn resolve_ref(&self, reference: &SymbolicRef, param: ParamType) -> Option<i64> {
            if reference.kind != param.ref_kind()? {
                return None;
            }
            match (param, reference.key.as_str()) {
                (ParamType::Item, "terror") => Some(296),
                (ParamType::Item, "love") => Some(292),
                (ParamType::Item, "sword") => Some(42),
                // NPC record id 2 belongs to rat; quest behaviour id 2 belongs to Ayla.
                (ParamType::Npc, "rat") => Some(2),
                (ParamType::NpcBehavior, "ayla") => Some(2),
                (ParamType::Map, "aeven") => Some(5),
                (ParamType::Class, "priest") => Some(2),
                (ParamType::Spell, "heal") => Some(3),
                _ => None,
            }
        }

        fn format_ref(&self, param: ParamType, id: i64) -> Option<SymbolicRef> {
            let kind = param.ref_kind()?;
            match (param, id) {
                (ParamType::Item, 296) => Some(SymbolicRef::new(kind, "terror")),
                (ParamType::Item, 292) => Some(SymbolicRef::new(kind, "love")),
                (ParamType::Npc, 2) => Some(SymbolicRef::new(kind, "rat")),
                (ParamType::NpcBehavior, 2) => Some(SymbolicRef::new(kind, "ayla")),
                (ParamType::Map, 5) => Some(SymbolicRef::new(kind, "aeven")),
                (ParamType::Class, 2) => Some(SymbolicRef::new(kind, "priest")),
                (ParamType::Spell, 3) => Some(SymbolicRef::new(kind, "heal")),
                _ => None,
            }
        }

        fn list_keys(&self, param: ParamType) -> Vec<RefCandidate> {
            match param {
                ParamType::Item => vec![
                    RefCandidate::new("terror", Some("Potion of Terror".to_owned())),
                    RefCandidate::new("love", Some("Potion of Love".to_owned())),
                ],
                ParamType::Npc => vec![RefCandidate::new("rat", Some("Ayla's Rat".to_owned()))],
                ParamType::NpcBehavior => {
                    vec![RefCandidate::new("ayla", Some("Ayla".to_owned()))]
                }
                ParamType::Map => vec![RefCandidate::new("aeven", Some("Aeven".to_owned()))],
                ParamType::Class => vec![RefCandidate::new("priest", Some("Priest".to_owned()))],
                ParamType::Spell => vec![RefCandidate::new("heal", Some("Heal".to_owned()))],
                _ => Vec::new(),
            }
        }

        fn display_name(&self, reference: &SymbolicRef, param: ParamType) -> Option<String> {
            self.resolve_ref(reference, param)?;
            match (param, reference.key.as_str()) {
                (ParamType::Item, "terror") => Some("Potion of Terror".to_owned()),
                (ParamType::Item, "love") => Some("Potion of Love".to_owned()),
                (ParamType::Item, "sword") => Some("Wooden Sword".to_owned()),
                (ParamType::Npc, "rat") => Some("Ayla's Rat".to_owned()),
                (ParamType::NpcBehavior, "ayla") => Some("Ayla".to_owned()),
                (ParamType::Map, "aeven") => Some("Aeven".to_owned()),
                (ParamType::Class, "priest") => Some("Priest".to_owned()),
                (ParamType::Spell, "heal") => Some("Heal".to_owned()),
                _ => Some(reference.key.clone()),
            }
        }

        fn catalog(&self) -> &Catalog {
            &self.catalog
        }
    }

    fn phrase(rule: &str) -> String {
        let source = format!("state begin {{ rule {rule} action End() }}\n");
        let parsed = parse(&source, Dialect::EoPlus);
        let call = parsed.ast.states[0].entries[0]
            .condition
            .as_ref()
            .unwrap_or_else(|| panic!("rule condition in {source}"));
        let env = MockEnv::new();
        rule_label(call, Some(&env))
    }

    #[test]
    fn rule_labels_are_plain_language_with_resolved_names() {
        assert_eq!(phrase("TalkedToNpc(@npc:ayla)"), "Talk to Ayla");
        assert_eq!(phrase("InputNpc(1)"), "Choose answer 1");
        assert_eq!(phrase("GotItems(@item:terror, 1)"), "Have Potion of Terror");
        assert_eq!(
            phrase("GotItems(@item:terror, 20)"),
            "Have 20 \u{00d7} Potion of Terror"
        );
        assert_eq!(phrase("LostItems(@item:love, 1)"), "Lose Potion of Love");
        assert_eq!(
            phrase("KilledNpcs(@npc:rat, 20)"),
            "Kill 20 \u{00d7} Ayla's Rat"
        );
        assert_eq!(phrase("KilledNpcs(@npc:rat)"), "Kill Ayla's Rat");
        assert_eq!(phrase("KilledPlayers(3)"), "Kill 3 players");
        assert_eq!(phrase("Die()"), "Die");
        assert_eq!(phrase("Disconnect()"), "Disconnect");
        assert_eq!(phrase("TimeElapsed(30)"), "After 30 seconds");
        assert_eq!(
            phrase("EnterCoord(@map:aeven, 4, 5)"),
            "Enter Aeven at (4, 5)"
        );
        assert_eq!(phrase("EnterMap(@map:aeven)"), "Enter Aeven");
        assert_eq!(phrase("LeaveMap(@map:aeven)"), "Leave Aeven");
        assert_eq!(
            phrase("LeaveCoord(@map:aeven, 4, 5)"),
            "Leave Aeven at (4, 5)"
        );
        assert_eq!(phrase("Always()"), "Always");
        assert_eq!(phrase("DoneDaily(3)"), "Complete 3 times today");
        assert_eq!(
            phrase("UsedItem(@item:terror, 2)"),
            "Use 2 \u{00d7} Potion of Terror"
        );
        assert_eq!(phrase("IsGender(1)"), "Be male");
        assert_eq!(phrase("IsClass(@class:priest)"), "Be Priest");
        assert_eq!(phrase("IsRace(2)"), "Be race 2");
        assert_eq!(phrase("IsWearing(@item:sword)"), "Wear Wooden Sword");
        assert_eq!(phrase("GotSpell(@spell:heal)"), "Know Heal");
        assert_eq!(phrase("GotSpell(@spell:heal, 4)"), "Know Heal at level 4+");
        assert_eq!(phrase("LostSpell(@spell:heal)"), "Don't know Heal");
        assert_eq!(phrase("UsedSpell(@spell:heal, 2)"), "Cast 2 \u{00d7} Heal");
        assert_eq!(phrase("CitizenOf(\"Aeven\")"), "Be citizen of Aeven");
        assert_eq!(phrase("Rolled(1, 6)"), "Roll 1 to 6");
        assert_eq!(phrase("StatIs(\"str\", 10)"), "STR is 10");
        assert_eq!(phrase("StatNot(\"int\", 5)"), "INT is not 5");
        assert_eq!(phrase("StatGreater(\"level\", 12)"), "Level > 12");
        assert_eq!(phrase("StatLess(\"agi\", 8)"), "AGI < 8");
        assert_eq!(
            phrase("StatBetween(\"con\", 5, 10)"),
            "CON between 5 and 10"
        );
        assert_eq!(phrase("StatRpn(\"level > 5\")"), "Formula: level > 5");
        assert_eq!(phrase("EquippedItem(@item:sword)"), "Equip Wooden Sword");
        assert_eq!(
            phrase("UnequippedItem(@item:sword)"),
            "Unequip Wooden Sword"
        );
    }

    #[test]
    fn rule_labels_resolve_raw_numeric_ids() {
        assert_eq!(phrase("KilledNpcs(2, 20)"), "Kill 20 \u{00d7} Ayla's Rat");
        assert_eq!(phrase("TalkedToNpc(2)"), "Talk to Ayla");
        assert_eq!(phrase("GotItems(296, 1)"), "Have Potion of Terror");
        assert_eq!(phrase("EnterMap(5)"), "Enter Aeven");
        assert_eq!(phrase("IsClass(2)"), "Be Priest");
    }

    fn measure_chars(text: &str) -> i32 {
        text.chars().count() as i32 * 5
    }

    #[test]
    fn wrap_keeps_two_lines_and_ellipsizes_only_when_needed() {
        let measure = |text: &str| measure_chars(text);
        let lines = wrap_measured("Kill 20 \u{00d7} Ayla's Rat", 60, 2, &measure);
        assert_eq!(lines, vec!["Kill 20 \u{00d7}", "Ayla's Rat"]);
        assert!(lines.len() <= 2);
        let long = wrap_measured(
            "Talk to Extremely Long Named Quest Character",
            80,
            2,
            &measure,
        );
        assert!(long.len() <= 2, "{long:?}");
        assert!(long.last().is_some_and(|line| line.ends_with('\u{2026}')));
        assert!(
            long[..long.len() - 1]
                .iter()
                .all(|line| !line.ends_with('\u{2026}'))
        );
    }

    #[test]
    fn ayla_graph_labels_use_names_and_lay_out_with_room() {
        let source = "Main\n{\n\tquestname \"Ayla's Quest\"\n\tversion 2\n}\n\nstate Begin\n{\n\tdesc \"Kill 20 rats\"\n\trule InputNpc(1) goto Reset\n\trule KilledNpcs(@npc:rat, 20) goto Talk1\n}\n\nstate Reset\n{\n\tdesc \"Give up\"\n\taction End()\n}\n\nstate Talk1\n{\n\tdesc \"Talk to Ayla\"\n\trule TalkedToNpc(@npc:ayla) goto Give\n}\n\nstate Give\n{\n\tdesc \"Give the potion\"\n\trule GotItems(@item:terror, 1) goto Done\n}\n\nstate Done\n{\n\tdesc \"Done\"\n\taction End()\n}\n";
        let env = MockEnv::new();
        let analysis = analyze(source, Dialect::Original, env.catalog(), Some(&env));
        let measure = |text: &str| measure_chars(text);
        let graph = QuestGraph::build(
            source,
            Dialect::Original,
            &analysis,
            None,
            Some(&env),
            &measure,
        );
        let labels: Vec<&str> = graph.edges.iter().map(|edge| edge.label.as_str()).collect();
        assert!(labels.contains(&"Choose answer 1"), "{labels:?}");
        assert!(
            labels.contains(&"Kill 20 \u{00d7} Ayla's Rat"),
            "{labels:?}"
        );
        assert!(labels.contains(&"Talk to Ayla"), "{labels:?}");
        assert!(labels.contains(&"Have Potion of Terror"), "{labels:?}");
        assert!(
            labels
                .iter()
                .all(|label| !label.contains("Npcs(") && !label.contains('@')),
            "no raw rules or references in labels: {labels:?}"
        );
        // Columns leave at least the minimum gap, and wider labels grow it.
        let mut xs: Vec<f32> = graph.nodes.iter().map(|node| node.x).collect();
        xs.sort_by(|a, b| a.total_cmp(b));
        xs.dedup();
        assert!(xs.len() >= 2);
        for pair in xs.windows(2) {
            assert!(
                pair[1] - pair[0] >= NODE_WIDTH + MIN_GAP_X - 0.1,
                "column gap {} is at least the minimum",
                pair[1] - pair[0] - NODE_WIDTH
            );
        }
        // Prepared labels stay inside their gaps and wrap to at most 2 lines.
        let canvas = (1024, 480);
        let (pan, zoom) = fit_view(&graph, canvas.0, canvas.1);
        let measure_ui = |text: &str, bold: bool| {
            (text.chars().count() as f32 * if bold { 6.4 } else { 5.0 }).ceil() as i32
        };
        let prepared = prepare(&graph, pan, zoom, None, None, None, canvas, &measure_ui);
        assert!(prepared.labels.iter().all(|label| label.lines.len() <= 2));
        assert!(prepared.labels.iter().all(|label| {
            label
                .lines
                .iter()
                .all(|line| !line.trim().is_empty() && !line.ends_with("\u{2026} "))
        }));
    }
}
