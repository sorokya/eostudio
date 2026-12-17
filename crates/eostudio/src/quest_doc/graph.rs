//! Read-only state-flow graph model and Canvas drawing (M8 D, DESIGN.md §6.6).
//!
//! States become boxes with their description; transitions come from rule
//! `goto`s and actions that change state (`SetState`, plus `End`/`Reset`/
//! `ResetDaily` when they target declared states). Edges are labelled by the
//! rule call. Layout is automatic layered left-to-right from the quest's root
//! state; unreachable states are marked in red and placed in a final column.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bevel::{Color, Drawing, Point, Rect};
use eostudio_quest::{Analysis, ArgValue, Dialect, Quest, RuleAction, Span, State};

pub const NODE_WIDTH: f32 = 200.0;
pub const NODE_HEIGHT: f32 = 48.0;
const GAP_X: f32 = 28.0;
const GAP_Y: f32 = 30.0;
const STACK_GAP: f32 = 32.0;
const MARGIN: f32 = 16.0;
const FIT_PADDING: f32 = 8.0;
const UNREACHABLE_EXTRA_GAP: f32 = 32.0;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphEdge {
    pub from: usize,
    pub to: usize,
    pub label: String,
}

#[derive(Debug, Clone, Default)]
pub struct QuestGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub width: f32,
    pub height: f32,
    /// BFS layers in order; each layer holds node indices (declaration order).
    layers: Vec<Vec<usize>>,
    /// Whether each layer is past the reachable layers (given extra gap).
    layer_unreachable: Vec<bool>,
}

impl QuestGraph {
    /// Builds the graph and automatic layered layout from a parsed analysis.
    pub fn build(source: &str, dialect: Dialect, analysis: &Analysis) -> Self {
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
            for target in state_transitions(source, dialect, ast, state) {
                let Some(to) = ast.state_index(dialect, &target.target) else {
                    continue;
                };
                let edge = GraphEdge {
                    from,
                    to,
                    label: target.label,
                };
                if !edges.iter().any(|existing| {
                    existing.from == edge.from
                        && existing.to == edge.to
                        && existing.label == edge.label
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
        let mut graph = Self {
            nodes,
            edges,
            width: 0.0,
            height: 0.0,
            layers: layer_rows,
            layer_unreachable,
        };
        graph.apply_layout(1);
        graph
    }

    /// Places the nodes in `stacks` side-by-side Layer stacks, spreading spacing for the
    /// chosen arrangement. One stack is the classic top-to-bottom flow.
    fn apply_layout(&mut self, stacks: usize) {
        if self.nodes.is_empty() {
            self.width = NODE_WIDTH + MARGIN * 2.0;
            self.height = NODE_HEIGHT + MARGIN * 2.0;
            return;
        }
        let layer_count = self.layers.len().max(1);
        let stacks = stacks.clamp(1, layer_count);
        let base = layer_count / stacks;
        let remainder = layer_count % stacks;
        let mut chunks: Vec<Vec<usize>> = Vec::with_capacity(stacks);
        let mut start = 0;
        for stack in 0..stacks {
            let count = base + usize::from(stack < remainder);
            let end = (start + count).min(self.layers.len());
            let mut chunk = Vec::new();
            for row in start..end {
                chunk.push(row);
            }
            chunks.push(chunk);
            start = end;
        }
        let row_width = |row: usize| -> f32 {
            let count = self.layers[row].len();
            count as f32 * NODE_WIDTH + count.saturating_sub(1) as f32 * GAP_X
        };
        let stack_widths: Vec<f32> = chunks
            .iter()
            .map(|rows| {
                rows.iter()
                    .map(|row| row_width(*row))
                    .fold(0.0_f32, f32::max)
            })
            .collect();
        let total_width = stack_widths.iter().sum::<f32>()
            + STACK_GAP * stacks.saturating_sub(1) as f32
            + MARGIN * 2.0;
        let stack_heights: Vec<f32> = chunks
            .iter()
            .map(|rows| {
                let mut inner = 0.0_f32;
                let mut added_unreachable_gap = false;
                for (index, row) in rows.iter().enumerate() {
                    if self.layer_unreachable.get(*row).copied().unwrap_or(false)
                        && !added_unreachable_gap
                    {
                        inner += UNREACHABLE_EXTRA_GAP;
                        added_unreachable_gap = true;
                    }
                    inner += NODE_HEIGHT;
                    if index + 1 < rows.len() {
                        inner += GAP_Y;
                    }
                }
                inner.max(NODE_HEIGHT)
            })
            .collect();
        let max_inner_height = stack_heights.iter().copied().fold(0.0_f32, f32::max);
        let mut cursor_x = MARGIN;
        for ((rows, stack_width), inner_height) in chunks
            .iter()
            .zip(stack_widths.iter())
            .zip(stack_heights.iter())
        {
            let mut y = MARGIN + (max_inner_height - inner_height) / 2.0;
            let mut added_unreachable_gap = false;
            for row in rows {
                if self.layer_unreachable.get(*row).copied().unwrap_or(false)
                    && !added_unreachable_gap
                {
                    y += UNREACHABLE_EXTRA_GAP;
                    added_unreachable_gap = true;
                }
                let col_width = row_width(*row);
                let mut x = cursor_x + (stack_width - col_width) / 2.0;
                for index in &self.layers[*row] {
                    let node = &mut self.nodes[*index];
                    node.x = x;
                    node.y = y;
                    node.width = NODE_WIDTH;
                    node.height = NODE_HEIGHT;
                    x += NODE_WIDTH + GAP_X;
                }
                y += NODE_HEIGHT + GAP_Y;
            }
            cursor_x += stack_width + STACK_GAP;
        }
        self.width = total_width;
        self.height = max_inner_height + MARGIN * 2.0;
    }

    /// Lays the graph out for an available canvas, choosing the arrangement of layer
    /// stacks that scales the spacing to use the canvas best (and leaves labels room).
    pub fn layout_for_canvas(&mut self, width: i32, height: i32) {
        if self.nodes.is_empty() || self.layers.is_empty() {
            return;
        }
        let w = width.max(80) as f32;
        let h = height.max(60) as f32;
        let avail_w = (w - FIT_PADDING * 2.0).max(40.0);
        let avail_h = (h - FIT_PADDING * 2.0).max(40.0);
        let mut best_stacks = 1;
        let mut best_score = -1.0_f32;
        for stacks in 1..=self.layers.len() {
            self.apply_layout(stacks);
            let score = (avail_w / self.width.max(1.0))
                .min(avail_h / self.height.max(1.0))
                .min(1.0);
            if score > best_score + 0.001 {
                best_score = score;
                best_stacks = stacks;
            }
        }
        self.apply_layout(best_stacks);
    }

    /// The edge under a canvas point (within a few pixels), for hover tooltips.
    pub fn edge_at(&self, pan: (f32, f32), zoom: f32, point: Point) -> Option<usize> {
        let mut pair_total: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for edge in &self.edges {
            *pair_total.entry((edge.from, edge.to)).or_default() += 1;
        }
        let mut pair_seen: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for (index, edge) in self.edges.iter().enumerate() {
            let from = self.nodes.get(edge.from)?;
            let to = self.nodes.get(edge.to)?;
            let (fx, fy, fw, fh) = (
                pan.0 + from.x * zoom,
                pan.1 + from.y * zoom,
                from.width * zoom,
                from.height * zoom,
            );
            let (tx, ty, tw, th) = (
                pan.0 + to.x * zoom,
                pan.1 + to.y * zoom,
                to.width * zoom,
                to.height * zoom,
            );
            let from_center = (fx + fw / 2.0, fy + fh / 2.0);
            let to_center = (tx + tw / 2.0, ty + th / 2.0);
            let pair = (edge.from, edge.to);
            let total = pair_total.get(&pair).copied().unwrap_or(1);
            let seen = pair_seen.entry(pair).or_default();
            let offset = if total > 1 {
                (*seen as f32 - (total - 1) as f32 / 2.0) * 11.0
            } else {
                0.0
            };
            *seen += 1;
            if edge.from == edge.to {
                let cx = from_center.0;
                let top = fy;
                let loop_h = 26.0 * zoom.max(0.5);
                let half = 16.0 * zoom.max(0.5);
                let px = point.x as f32;
                let py = point.y as f32;
                if px >= cx - half - 4.0
                    && px <= cx + half + 4.0
                    && py >= top - loop_h - 6.0
                    && py <= top + 4.0
                {
                    return Some(index);
                }
                continue;
            }
            let dx = to_center.0 - from_center.0;
            let dy = to_center.1 - from_center.1;
            let len = (dx * dx + dy * dy).sqrt().max(0.001);
            let px = -dy / len;
            let py = dx / len;
            let start_world = boundary_point(
                (from.x, from.y, from.width, from.height),
                Some((to.x + to.width / 2.0, to.y + to.height / 2.0)),
            );
            let end_world = boundary_point(
                (to.x, to.y, to.width, to.height),
                Some((from.x + from.width / 2.0, from.y + from.height / 2.0)),
            );
            let start = screen_point(
                pan,
                zoom,
                start_world.0 + px * offset / zoom.max(0.01),
                start_world.1 + py * offset / zoom.max(0.01),
            );
            let end = screen_point(
                pan,
                zoom,
                end_world.0 + px * offset / zoom.max(0.01),
                end_world.1 + py * offset / zoom.max(0.01),
            );
            let (ax, ay) = (start.x as f32, start.y as f32);
            let (bx, by) = (end.x as f32, end.y as f32);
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

struct Transition {
    target: String,
    label: String,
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

fn entry_label(source: &str, entry: &eostudio_quest::Entry) -> String {
    if let Some(condition) = &entry.condition {
        return span_text(source, condition.span);
    }
    match &entry.action {
        RuleAction::Goto { .. } => "goto".to_owned(),
        RuleAction::Call(call) => span_text(source, call.span),
    }
}

fn state_transitions(
    source: &str,
    dialect: Dialect,
    ast: &Quest,
    state: &State,
) -> Vec<Transition> {
    let mut out = Vec::new();
    for entry in &state.entries {
        let label = entry_label(source, entry);
        match &entry.action {
            RuleAction::Goto { target, .. } => out.push(Transition {
                target: target.value.clone(),
                label,
            }),
            RuleAction::Call(call) => match call.name.as_str() {
                "setstate" => {
                    if let Some(ArgValue::String(target)) = call.args.first().map(|a| &a.value) {
                        out.push(Transition {
                            target: target.value.clone(),
                            label,
                        });
                    }
                }
                "end" => {
                    if let Some(target) = declared_state(ast, dialect, "end") {
                        out.push(Transition { target, label });
                    }
                }
                "reset" | "resetdaily" | "donedaily" => {
                    if let Some(target) = declared_state(ast, dialect, "done") {
                        out.push(Transition { target, label });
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

fn truncate_chars(text: &str, max: usize) -> String {
    let max = max.max(1);
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() && max > 1 {
        let mut prefix: String = head.chars().take(max - 1).collect();
        prefix.push('\u{2026}');
        prefix
    } else {
        head
    }
}

fn wrap_text(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let max_chars = max_chars.max(4);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        let current_len = current.chars().count();
        let needed = if current.is_empty() {
            word_len
        } else {
            current_len + 1 + word_len
        };
        if needed <= max_chars {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        } else {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                if lines.len() == max_lines {
                    break;
                }
            }
            if word_len > max_chars {
                let chunk = truncate_chars(word, max_chars);
                lines.push(chunk);
                if lines.len() == max_lines {
                    break;
                }
            } else {
                current.push_str(word);
            }
        }
    }
    if !current.is_empty() && lines.len() < max_lines {
        lines.push(current);
    }
    lines.truncate(max_lines);
    lines
}

/// Draws the graph in canvas logical pixels. `pan` and `zoom` map world
/// coordinates to the canvas.
pub fn draw(
    drawing: &mut Drawing,
    graph: &QuestGraph,
    pan: (f32, f32),
    zoom: f32,
    selected: Option<usize>,
    hover: Option<usize>,
    canvas_size: (i32, i32),
) {
    let (canvas_width, canvas_height) = canvas_size;
    if graph.nodes.is_empty() {
        drawing.text(Point::new(12, 12), "This quest has no states.", NODE_DESC);
        return;
    }
    let node_rect = |node: &GraphNode| -> (f32, f32, f32, f32) {
        (
            pan.0 + node.x * zoom,
            pan.1 + node.y * zoom,
            node.width * zoom,
            node.height * zoom,
        )
    };

    // Group parallel edges so their labels do not sit on top of each other.
    let mut pair_total: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for edge in &graph.edges {
        *pair_total.entry((edge.from, edge.to)).or_default() += 1;
    }
    let mut pair_seen: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut labels: Vec<(Point, String)> = Vec::new();
    for edge in &graph.edges {
        let from = &graph.nodes[edge.from];
        let to = &graph.nodes[edge.to];
        let (fx, fy, fw, fh) = node_rect(from);
        let (tx, ty, tw, th) = node_rect(to);
        let from_center = (fx + fw / 2.0, fy + fh / 2.0);
        let to_center = (tx + tw / 2.0, ty + th / 2.0);
        let pair = (edge.from, edge.to);
        let total = pair_total.get(&pair).copied().unwrap_or(1);
        let seen = pair_seen.entry(pair).or_default();
        let offset = if total > 1 {
            (*seen as f32 - (total - 1) as f32 / 2.0) * 11.0
        } else {
            0.0
        };
        *seen += 1;
        if edge.from == edge.to {
            let cx = from_center.0;
            let top = fy;
            let loop_h = 26.0 * zoom.max(0.5);
            let half = 16.0 * zoom.max(0.5);
            let start = Point::new(cx.round() as i32, top.round() as i32);
            let p1 = Point::new(
                (cx - half).round() as i32,
                (top - loop_h / 2.0).round() as i32,
            );
            let p2 = Point::new(
                (cx + half).round() as i32,
                (top - loop_h / 2.0).round() as i32,
            );
            let p3 = Point::new((cx + half).round() as i32, top.round() as i32);
            let end = Point::new((cx + half * 0.5).round() as i32, top.round() as i32);
            drawing
                .line(start, p1, EDGE)
                .line(p1, p2, EDGE)
                .line(p2, p3, EDGE)
                .line(p3, end, EDGE);
            arrow_head(drawing, p3, end, EDGE);
            labels.push((
                Point::new(cx.round() as i32, (top - loop_h - 8.0).round() as i32),
                edge.label.clone(),
            ));
            continue;
        }
        let dx = to_center.0 - from_center.0;
        let dy = to_center.1 - from_center.1;
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        let px = -dy / len;
        let py = dx / len;
        let start_world = boundary_point(
            (from.x, from.y, from.width, from.height),
            Some((to.x + to.width / 2.0, to.y + to.height / 2.0)),
        );
        let end_world = boundary_point(
            (to.x, to.y, to.width, to.height),
            Some((from.x + from.width / 2.0, from.y + from.height / 2.0)),
        );
        let start = screen_point(
            pan,
            zoom,
            start_world.0 + px * offset / zoom.max(0.01),
            start_world.1 + py * offset / zoom.max(0.01),
        );
        let end = screen_point(
            pan,
            zoom,
            end_world.0 + px * offset / zoom.max(0.01),
            end_world.1 + py * offset / zoom.max(0.01),
        );
        // Pull the end back so the arrow tip sits on the target box edge.
        let ex = end.x - start.x;
        let ey = end.y - start.y;
        let elen = ((ex * ex + ey * ey) as f32).sqrt().max(1.0);
        let arrow = 8.0_f32;
        let base = Point::new(
            (end.x as f32 - ex as f32 / elen * arrow).round() as i32,
            (end.y as f32 - ey as f32 / elen * arrow).round() as i32,
        );
        drawing.line(start, base, EDGE);
        arrow_head(drawing, base, end, EDGE);
        let mid = Point::new(
            (start.x + end.x) / 2,
            ((start.y + end.y) / 2) - 6 + (offset * 0.5).round() as i32,
        );
        labels.push((mid, edge.label.clone()));
    }

    // Edge labels, masked with the background so the line does not strike
    // through; nudge overlapping labels apart and clear of the state boxes.
    let node_rects: Vec<Rect> = graph
        .nodes
        .iter()
        .map(|node| {
            let (x, y, w, h) = node_rect(node);
            Rect::new(
                x.round() as i32,
                y.round() as i32,
                w.round() as i32,
                h.round() as i32,
            )
        })
        .collect();
    let mut placed_labels: Vec<Rect> = Vec::new();
    let mut label_offsets_x = vec![0];
    let mut step = 24;
    while step <= canvas_width.max(240) {
        label_offsets_x.push(-step);
        label_offsets_x.push(step);
        step += 24;
    }
    let mut label_offsets_y = vec![0];
    let mut step = 16;
    while step <= canvas_height.max(120) {
        label_offsets_y.push(-step);
        label_offsets_y.push(step);
        step += 16;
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
    let collides = |rect: Rect, placed: &[Rect]| {
        rect.x < 2
            || rect.y < 2
            || rect.right() > max_x
            || rect.bottom() > max_y
            || placed.iter().any(|other| rects_overlap(rect, *other))
            || node_rects.iter().any(|other| rects_overlap(rect, *other))
    };
    let find_place =
        |text: &str, preferred_x: i32, preferred_y: i32, placed: &[Rect]| -> Option<Rect> {
            let width = text.chars().count() as i32 * 6 + 6;
            for dy in &label_offsets_y {
                for dx in &label_offsets_x {
                    let candidate =
                        Rect::new(preferred_x - width / 2 + *dx, preferred_y + *dy, width, 14);
                    if !collides(candidate, placed) {
                        return Some(candidate);
                    }
                }
            }
            None
        };
    for (at, label) in labels {
        if zoom < 0.35 {
            continue;
        }
        let mut drawn: Option<(Rect, String)> =
            find_place(&label, at.x, at.y, &placed_labels).map(|rect| (rect, label.clone()));
        if drawn.is_none() {
            let char_count = label.chars().count();
            for max in (8..char_count).rev() {
                let text = truncate_chars(&label, max);
                if let Some(rect) = find_place(&text, at.x, at.y, &placed_labels) {
                    drawn = Some((rect, text));
                    break;
                }
            }
        }
        let (chosen, text) = if let Some(drawn) = drawn {
            drawn
        } else {
            let text = truncate_chars(&label, 8);
            let width = text.chars().count() as i32 * 6 + 6;
            let x = (at.x - width / 2).clamp(2, (max_x - width).max(2));
            let y = at.y.clamp(2, (max_y - 14).max(2));
            (Rect::new(x, y, width, 14), text)
        };
        placed_labels.push(chosen);
        drawing.fill_rect(chosen, BACKGROUND);
        drawing.text(Point::new(chosen.x + 3, chosen.y + 1), text, EDGE_LABEL);
    }

    // State boxes.
    for (index, node) in graph.nodes.iter().enumerate() {
        let (x, y, w, h) = node_rect(node);
        let rect = Rect::new(
            x.round() as i32,
            y.round() as i32,
            w.round() as i32,
            h.round() as i32,
        );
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
        drawing.fill_rect(rect, fill);
        drawing.frame_rect(rect, border);
        if selected == Some(index) {
            drawing.frame_rect(
                Rect::new(rect.x + 1, rect.y + 1, rect.width - 2, rect.height - 2),
                NODE_BORDER,
            );
        }
        drawing.push_clip(rect);
        let pad = (8.0 * zoom).max(4.0).round() as i32;
        let max_chars = (((rect.width - pad * 2) / 6).max(4)) as usize;
        let title = truncate_chars(&node.state, max_chars);
        drawing.bold_text(Point::new(rect.x + pad, rect.y + 3), title, NODE_TITLE);
        if node.unreachable {
            if rect.height >= 42 {
                let lines = wrap_text(&node.desc, max_chars, 1);
                if let Some(line) = lines.first() {
                    drawing.text(Point::new(rect.x + pad, rect.y + 17), line, NODE_DESC);
                }
                drawing.text(
                    Point::new(rect.x + pad, rect.y + 31),
                    "unreachable",
                    UNREACHABLE_TEXT,
                );
            } else if rect.height >= 26 {
                drawing.text(
                    Point::new(rect.x + pad, rect.y + 17),
                    "unreachable",
                    UNREACHABLE_TEXT,
                );
            }
        } else {
            let desc_lines = if rect.height >= 42 {
                2
            } else if rect.height >= 26 {
                1
            } else {
                0
            };
            if desc_lines > 0 {
                let lines = wrap_text(&node.desc, max_chars, desc_lines);
                if lines.is_empty() {
                    drawing.text(
                        Point::new(rect.x + pad, rect.y + 17),
                        "(no description)",
                        NODE_DESC,
                    );
                } else {
                    for (line_index, line) in lines.iter().enumerate() {
                        drawing.text(
                            Point::new(rect.x + pad, rect.y + 17 + line_index as i32 * 13),
                            line,
                            NODE_DESC,
                        );
                    }
                }
            }
        }
        drawing.pop_clip();
    }
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn boundary_point(rect: (f32, f32, f32, f32), toward: Option<(f32, f32)>) -> (f32, f32) {
    let (x, y, w, h) = rect;
    let cx = x + w / 2.0;
    let cy = y + h / 2.0;
    let Some((tx, ty)) = toward else {
        return (cx, cy);
    };
    let dx = tx - cx;
    let dy = ty - cy;
    if dx.abs() < f32::EPSILON && dy.abs() < f32::EPSILON {
        return (cx, cy);
    }
    let mut t = f32::MAX;
    if dx > 0.0 {
        t = t.min((x + w - cx) / dx);
    } else if dx < 0.0 {
        t = t.min((x - cx) / dx);
    }
    if dy > 0.0 {
        t = t.min((y + h - cy) / dy);
    } else if dy < 0.0 {
        t = t.min((y - cy) / dy);
    }
    if !t.is_finite() || t < 0.0 {
        t = 0.0;
    }
    (cx + dx * t, cy + dy * t)
}

fn arrow_head(drawing: &mut Drawing, from: Point, to: Point, color: Color) {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = ((dx * dx + dy * dy) as f32).sqrt().max(1.0);
    let ux = dx as f32 / len;
    let uy = dy as f32 / len;
    let side = 4.5_f32;
    let back = 8.0_f32;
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
        .clamp(0.4, 1.0);
    let pan = (
        (w - graph.width * zoom) / 2.0,
        (h - graph.height * zoom) / 2.0,
    );
    (pan, zoom)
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
    let new_zoom = (zoom * factor).clamp(0.35, 3.0);
    let ax = anchor.x as f32;
    let ay = anchor.y as f32;
    let pan = (
        ax - (ax - pan.0) * (new_zoom / zoom.max(0.01)),
        ay - (ay - pan.1) * (new_zoom / zoom.max(0.01)),
    );
    (pan, new_zoom)
}
