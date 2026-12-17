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

pub const NODE_WIDTH: f32 = 184.0;
pub const NODE_HEIGHT: f32 = 48.0;
/// Horizontal gap between two layers: enough room to draw the rule labels
/// between the state boxes instead of on top of them.
const GAP_X: f32 = 150.0;
const GAP_Y: f32 = 28.0;
const MARGIN: f32 = 20.0;
const FIT_PADDING: f32 = 8.0;
const UNREACHABLE_GAP_X: f32 = 40.0;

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

type EdgePolyline = (Vec<(f32, f32)>, Option<(f32, f32)>);
type GraphLabel = (String, Point, Option<(i32, i32)>);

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
        graph.apply_layout();
        graph
    }

    /// Places the BFS layers left to right as columns, nodes stacked top to
    /// bottom inside each column, with a generous gap for edge labels.
    fn apply_layout(&mut self) {
        if self.nodes.is_empty() {
            self.width = NODE_WIDTH + MARGIN * 2.0;
            self.height = NODE_HEIGHT + MARGIN * 2.0;
            return;
        }
        let layers = self.layers.clone();
        let column_heights: Vec<f32> = layers
            .iter()
            .map(|layer| {
                let count = layer.len().max(1) as f32;
                (count * NODE_HEIGHT + layer.len().saturating_sub(1) as f32 * GAP_Y)
                    .max(NODE_HEIGHT)
            })
            .collect();
        let max_height = column_heights.iter().copied().fold(0.0_f32, f32::max);
        let mut cursor_x = MARGIN;
        let mut previous_unreachable = false;
        for (column_index, layer) in layers.iter().enumerate() {
            let unreachable = self
                .layer_unreachable
                .get(column_index)
                .copied()
                .unwrap_or(false);
            if column_index > 0 {
                cursor_x += NODE_WIDTH
                    + GAP_X
                    + if unreachable && !previous_unreachable {
                        UNREACHABLE_GAP_X
                    } else {
                        0.0
                    };
            }
            previous_unreachable = unreachable;
            let height = column_heights[column_index];
            let mut y = MARGIN + (max_height - height) / 2.0;
            for &index in layer {
                let node = &mut self.nodes[index];
                node.x = cursor_x;
                node.y = y;
                node.width = NODE_WIDTH;
                node.height = NODE_HEIGHT;
                y += NODE_HEIGHT + GAP_Y;
            }
        }
        self.width = cursor_x + NODE_WIDTH + MARGIN;
        self.height = max_height + MARGIN * 2.0;
    }

    /// Lays the graph out for an available canvas. The layered left-to-right
    /// layout is fixed; the canvas scales and centres it with [`fit_view`].
    pub fn layout_for_canvas(&mut self, _width: i32, _height: i32) {
        if self.nodes.is_empty() {
            return;
        }
        self.apply_layout();
    }

    fn edge_parallel_offset(&self, edge_index: usize) -> f32 {
        let pair = {
            let edge = &self.edges[edge_index];
            (edge.from, edge.to)
        };
        let total = self
            .edges
            .iter()
            .filter(|edge| (edge.from, edge.to) == pair)
            .count();
        if total <= 1 {
            return 0.0;
        }
        let seen = self.edges[..edge_index]
            .iter()
            .filter(|edge| (edge.from, edge.to) == pair)
            .count();
        (seen as f32 - (total - 1) as f32 / 2.0) * 9.0
    }

    /// World-space polyline for an edge between distinct nodes, plus the
    /// horizontal gap available for its label when the edge goes to a later
    /// layer.
    fn edge_world_polyline(&self, edge_index: usize) -> EdgePolyline {
        let edge = &self.edges[edge_index];
        let from = &self.nodes[edge.from];
        let to = &self.nodes[edge.to];
        let offset = self.edge_parallel_offset(edge_index);
        if to.x > from.x + from.width + 1.0 {
            let y1 = (from.y + from.height / 2.0 + offset)
                .clamp(from.y + 7.0, from.y + from.height - 7.0);
            let y2 = (to.y + to.height / 2.0 + offset).clamp(to.y + 7.0, to.y + to.height - 7.0);
            let start = (from.x + from.width, y1);
            let end = (to.x, y2);
            return (vec![start, end], Some((start.0, end.0)));
        }
        if (to.x - from.x).abs() <= 1.0 {
            // Same column: route out to the right of the column.
            let route_x = from.x + from.width + 26.0;
            let y1 = from.y + from.height / 2.0 + offset;
            let y2 = to.y + to.height / 2.0 + offset;
            return (
                vec![
                    (from.x + from.width, y1),
                    (route_x, y1),
                    (route_x, y2),
                    (to.x + to.width, y2),
                ],
                None,
            );
        }
        // Back edge to an earlier column: route along the bottom channel.
        let bottom = self.height - MARGIN * 0.55;
        let x1 = from.x + from.width / 2.0 + offset;
        let x2 = to.x + to.width / 2.0 + offset;
        (
            vec![
                (x1, from.y + from.height),
                (x1, bottom),
                (x2, bottom),
                (x2, to.y + to.height),
            ],
            None,
        )
    }

    fn edge_screen_polyline(&self, pan: (f32, f32), zoom: f32, edge_index: usize) -> Vec<Point> {
        self.edge_world_polyline(edge_index)
            .0
            .into_iter()
            .map(|(x, y)| screen_point(pan, zoom, x, y))
            .collect()
    }

    /// The edge under a canvas point (within a few pixels), for hover tooltips.
    pub fn edge_at(&self, pan: (f32, f32), zoom: f32, point: Point) -> Option<usize> {
        for (index, edge) in self.edges.iter().enumerate() {
            let from = self.nodes.get(edge.from)?;
            let to = self.nodes.get(edge.to)?;
            let (fx, fy, fw) = (
                pan.0 + from.x * zoom,
                pan.1 + from.y * zoom,
                from.width * zoom,
            );
            if edge.from == edge.to {
                let cx = fx + fw / 2.0;
                let top = fy;
                let loop_h = 26.0 * zoom.max(0.5);
                let half = 18.0 * zoom.max(0.5);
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
            let _ = to;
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

    // Edges first, then state boxes, then labels on top of both so a label is
    // never hidden by a box or struck through by an edge.
    let mut labels: Vec<GraphLabel> = Vec::new();
    for (index, edge) in graph.edges.iter().enumerate() {
        let from = &graph.nodes[edge.from];
        let (fx, fy, fw) = (
            pan.0 + from.x * zoom,
            pan.1 + from.y * zoom,
            from.width * zoom,
        );
        if edge.from == edge.to {
            let cx = fx + fw / 2.0;
            let top = fy;
            let loop_h = 26.0 * zoom.max(0.5);
            let half = 18.0 * zoom.max(0.5);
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
                edge.label.clone(),
                Point::new(cx.round() as i32, (top - loop_h - 10.0).round() as i32),
                None,
            ));
            continue;
        }
        let (world_points, gap_world) = graph.edge_world_polyline(index);
        let points: Vec<Point> = world_points
            .iter()
            .map(|(x, y)| screen_point(pan, zoom, *x, *y))
            .collect();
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
                drawing.line(start, base, EDGE);
                arrow_head(drawing, base, end, EDGE);
            } else {
                drawing.line(start, end, EDGE);
            }
        }
        let anchor = if let Some((gap_left, gap_right)) = gap_world {
            let left = (pan.0 + gap_left * zoom).round() as i32;
            let right = (pan.0 + gap_right * zoom).round() as i32;
            let mid_y = ((points[0].y + points[points.len() - 1].y) / 2).max(4);
            (Point::new((left + right) / 2, mid_y), Some((left, right)))
        } else {
            let start = points.first().copied().unwrap_or(Point::new(0, 0));
            let next = points.get(1).copied().unwrap_or(start);
            (
                Point::new((start.x + next.x) / 2, (start.y + next.y) / 2),
                None,
            )
        };
        labels.push((edge.label.clone(), anchor.0, anchor.1));
    }

    // State boxes.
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
        drawing.fill_rect(rect, fill);
        drawing.frame_rect(rect, border);
        if selected == Some(index) {
            drawing.frame_rect(
                Rect::new(rect.x + 1, rect.y + 1, rect.width - 2, rect.height - 2),
                NODE_BORDER,
            );
        }
        drawing.push_clip(rect);
        let pad = (8.0 * zoom).max(3.0).round() as i32;
        let max_chars = (((rect.width - pad * 2) as f32 / 6.0).round().max(4.0)) as usize;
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

    // Edge labels, wrapped into the gap between columns and moved off any
    // other label or state box.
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
    for (label, at, gap) in labels {
        if zoom < 0.35 {
            continue;
        }
        let (max_chars, max_lines) = match gap {
            Some((left, right)) => {
                let width = ((right - left - 8) / 6).clamp(8, 46) as usize;
                (width, 3)
            }
            None => (26usize, 2),
        };
        let mut lines = wrap_text(&label, max_chars, max_lines);
        if lines.is_empty() {
            continue;
        }
        // Mark truncation when the label did not fit in the wrapped lines.
        let full: String = label.split_whitespace().collect::<Vec<_>>().join(" ");
        let shown = lines.join(" ");
        if shown != full
            && let Some(last) = lines.last_mut()
            && !last.ends_with('\u{2026}')
        {
            let mut chars = last.chars().collect::<Vec<_>>();
            if chars.len() > 1 {
                chars.pop();
                chars.push('\u{2026}');
            }
            *last = chars.into_iter().collect();
        }
        let width = lines
            .iter()
            .map(|line| line.chars().count() as i32)
            .max()
            .unwrap_or(1)
            * 6
            + 8;
        let height = lines.len() as i32 * 13 + 2;
        let mut chosen: Option<Rect> = None;
        if let Some((left, right)) = gap {
            let center_x = (left + right) / 2;
            let x = (center_x - width / 2).clamp(left + 2, (right - width - 2).max(left + 2));
            let base_y = at.y - height / 2;
            let mut offsets: Vec<i32> = vec![0];
            let mut step = 14;
            while step <= canvas_height.max(120) {
                offsets.push(-step);
                offsets.push(step);
                step += 14;
            }
            for dy in offsets {
                let rect = Rect::new(x, base_y + dy, width, height);
                if !collides(rect, &placed_labels) {
                    chosen = Some(rect);
                    break;
                }
            }
        } else {
            let base_x = at.x - width / 2;
            let base_y = at.y - height / 2;
            let mut offsets: Vec<(i32, i32)> = vec![(0, 0)];
            let mut step = 16;
            while step <= canvas_width.max(240) {
                offsets.push((-step, 0));
                offsets.push((step, 0));
                step += 16;
            }
            let mut y_step = 14;
            while y_step <= canvas_height.max(120) {
                offsets.push((0, -y_step));
                offsets.push((0, y_step));
                y_step += 14;
            }
            for (dx, dy) in offsets {
                let rect = Rect::new(base_x + dx, base_y + dy, width, height);
                if !collides(rect, &placed_labels) {
                    chosen = Some(rect);
                    break;
                }
            }
        }
        let rect = chosen.unwrap_or_else(|| {
            let x = (at.x - width / 2).clamp(2, (max_x - width).max(2));
            let y = (at.y - height / 2).clamp(2, (max_y - height).max(2));
            Rect::new(x, y, width, height)
        });
        placed_labels.push(rect);
        drawing.fill_rect(rect, BACKGROUND);
        for (line_index, line) in lines.iter().enumerate() {
            drawing.text(
                Point::new(rect.x + 4, rect.y + 2 + line_index as i32 * 13),
                line,
                EDGE_LABEL,
            );
        }
    }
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
        .clamp(0.25, 1.0);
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
