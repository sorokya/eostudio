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
const GAP_X: f32 = 36.0;
const GAP_Y: f32 = 30.0;
const MARGIN: f32 = 24.0;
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
        // Automatic layered layout, top to bottom: state flow reads downward
        // and the gaps between rows leave room for edge labels.
        let max_column_width = columns
            .values()
            .map(|column| {
                column.len() as f32 * NODE_WIDTH + (column.len().saturating_sub(1)) as f32 * GAP_X
            })
            .fold(0.0_f32, f32::max);
        let mut width = max_column_width + MARGIN * 2.0;
        let mut height = 0.0_f32;
        for (layer, column) in &columns {
            let col_width =
                column.len() as f32 * NODE_WIDTH + (column.len().saturating_sub(1)) as f32 * GAP_X;
            let y = MARGIN
                + *layer as f32 * (NODE_HEIGHT + GAP_Y)
                + if max_layer.is_some_and(|max| *layer > max) {
                    UNREACHABLE_EXTRA_GAP
                } else {
                    0.0
                };
            let mut x = MARGIN + (max_column_width - col_width) / 2.0;
            for index in column {
                let node = &mut nodes[*index];
                node.x = x;
                node.y = y;
                x += NODE_WIDTH + GAP_X;
                width = width.max(node.x + node.width + MARGIN);
                height = height.max(node.y + node.height + MARGIN);
            }
        }
        if nodes.is_empty() {
            width = NODE_WIDTH + MARGIN * 2.0;
            height = NODE_HEIGHT + MARGIN * 2.0;
        }
        Self {
            nodes,
            edges,
            width,
            height,
        }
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
        return truncate_label(&span_text(source, condition.span));
    }
    match &entry.action {
        RuleAction::Goto { .. } => "goto".to_owned(),
        RuleAction::Call(call) => truncate_label(&span_text(source, call.span)),
    }
}

fn truncate_label(text: &str) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(26).collect();
    if chars.next().is_some() {
        format!("{head}\u{2026}")
    } else {
        head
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
) {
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
    for (at, label) in labels {
        if zoom < 0.45 {
            continue;
        }
        let text = truncate_chars(&label, 22);
        let width = text.chars().count() as i32 * 6 + 6;
        let preferred = Rect::new(at.x - width / 2, at.y, width, 14);
        let collides = |rect: Rect, placed: &[Rect]| {
            rect.x < 2
                || rect.y < 2
                || placed.iter().any(|other| rects_overlap(rect, *other))
                || node_rects.iter().any(|other| rects_overlap(rect, *other))
        };
        let mut chosen = preferred;
        'search: for dy in [0, -16, 16, -32, 32, -48, 48] {
            for dx in [0, -36, 36, -72, 72, -108, 108, -144, 144, -180, 180] {
                let candidate = Rect::new(
                    preferred.x + dx,
                    preferred.y + dy,
                    preferred.width,
                    preferred.height,
                );
                if !collides(candidate, &placed_labels) {
                    chosen = candidate;
                    break 'search;
                }
            }
        }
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
    let padding = 10.0_f32;
    let avail_w = (w - padding * 2.0).max(40.0);
    let avail_h = (h - padding * 2.0).max(40.0);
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
