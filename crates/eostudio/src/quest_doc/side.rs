//! The quest editor's right-hand panel: the states list and the Used in This Quest tree.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use bevel::{
    Align, Column, GroupBox, Handle, ImageList, ListItem, ListView, ListViewStyle, NodeId, Panel,
    Splitter, TreeNode, TreeView, Ui,
};
use eostudio_quest::{Analysis, RefKind, Span};

use crate::msg::{Msg, QuestMsg, UsedRefAction};

use super::env::QuestEnvView;
use super::refs::{self, RefOccurrence};

/// One row of the states list.
#[derive(Debug, Clone)]
pub struct QuestStateRow {
    pub name: String,
    pub span: Span,
}

/// One place a reference is used.
#[derive(Debug, Clone)]
pub struct UsePlace {
    pub span: Span,
    pub state: String,
    pub line: u32,
}

/// What a tree node in the Used in This Quest panel stands for.
#[derive(Debug, Clone)]
pub enum UsedNode {
    Group(RefKind),
    Record {
        kind: RefKind,
        key: String,
        display: String,
        places: Vec<UsePlace>,
    },
    Use {
        kind: RefKind,
        key: String,
        display: String,
        span: Span,
        state: String,
        line: u32,
    },
}

impl UsedNode {
    pub fn stable_key(&self) -> String {
        match self {
            Self::Group(kind) => format!("group:{}", kind.name()),
            Self::Record { kind, key, .. } => format!("record:{}:{key}", kind.name()),
            Self::Use {
                kind, key, span, ..
            } => format!("use:{}:{key}:{}", kind.name(), span.start),
        }
    }

    /// The reference record a row belongs to, with its display name.
    pub fn record(&self) -> Option<(RefKind, String, String)> {
        match self {
            Self::Record {
                kind, key, display, ..
            }
            | Self::Use {
                kind, key, display, ..
            } => Some((*kind, key.clone(), display.clone())),
            Self::Group(_) => None,
        }
    }

    pub fn place(&self) -> Option<(&str, u32, Span)> {
        match self {
            Self::Use {
                state, line, span, ..
            } => Some((state.as_str(), *line, *span)),
            Self::Record { places, .. } => places
                .first()
                .map(|place| (place.state.as_str(), place.line, place.span)),
            Self::Group(_) => None,
        }
    }
}

/// A record row summary, used by tests and the panel sync.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct UsedRecordSummary {
    pub kind: RefKind,
    pub key: String,
    pub display: String,
    pub known: bool,
    pub uses: usize,
}

/// The side panel's widgets and current model.
pub struct QuestSide {
    pub panel: Handle<Panel>,
    pub splitter: Handle<Splitter>,
    pub states_group: Handle<GroupBox>,
    pub states_list: Handle<ListView<Msg>>,
    pub used_tree: Handle<TreeView<Msg>>,
    pub visible: bool,
    pub width: i32,
    pub states: Vec<QuestStateRow>,
    pub state_names: Vec<String>,
    pub current_state: Option<String>,
    pub nodes: HashMap<NodeId, UsedNode>,
    /// The last expansion state of each stable node key.
    pub expansion: HashMap<String, bool>,
    pub records: Vec<UsedRecordSummary>,
}

/// Builds the side panel inside `source_sheet` and returns its handles.
pub fn build(
    ui: &mut Ui<Msg>,
    source_sheet: bevel::Handle<bevel::TabSheet>,
    doc_key: &crate::documents::DocKey,
) -> QuestSide {
    let width = 280;
    let panel = ui.add(
        source_sheet,
        Panel::new()
            .bevel_outer(bevel::Bevel::None)
            .align(Align::Right)
            .visible(false)
            .bounds(0, 0, width, 200),
    );
    let states_group = ui.add(
        panel,
        GroupBox::new("States")
            .align(Align::Top)
            .bounds(0, 0, width, 132),
    );
    let states_list = ui.add(
        states_group,
        ListView::new()
            .with_accessible_name("Quest states")
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(false)
            .align(Align::Client)
            .bounds(0, 0, 200, 100)
            .column(Column::new("State").with_width(width - 30))
            .virtual_rows(0, |_| ListItem::new(""))
            .on_click({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Quest(QuestMsg::StateClick {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );
    let used_group = ui.add(
        panel,
        GroupBox::new("Used in This Quest")
            .align(Align::Client)
            .bounds(0, 0, width, 200),
    );
    let used_tree = ui.add(
        used_group,
        TreeView::new()
            .with_accessible_name("References used in this quest")
            .show_lines(false)
            .show_buttons(true)
            .show_root(true)
            .hide_selection(false)
            .with_images(ImageList::new(16, 16))
            .align(Align::Client)
            .bounds(0, 0, 200, 200)
            .on_click({
                let doc = doc_key.clone();
                move |node| {
                    Msg::Quest(QuestMsg::UsedClick {
                        doc: doc.clone(),
                        node,
                    })
                }
            })
            .on_activate({
                let doc = doc_key.clone();
                move |node| {
                    Msg::Quest(QuestMsg::UsedActivate {
                        doc: doc.clone(),
                        node,
                    })
                }
            })
            .on_context_menu({
                let doc = doc_key.clone();
                move |node, point| {
                    Msg::Quest(QuestMsg::UsedContext {
                        doc: doc.clone(),
                        node,
                        point,
                    })
                }
            }),
    );
    let splitter = ui.add(
        source_sheet,
        Splitter::new()
            .align(Align::Right)
            .min_size(120)
            .visible(false),
    );
    let _ = used_group;
    QuestSide {
        panel,
        splitter,
        states_group,
        states_list,
        used_tree,
        visible: false,
        width,
        states: Vec::new(),
        state_names: Vec::new(),
        current_state: None,
        nodes: HashMap::new(),
        expansion: HashMap::new(),
        records: Vec::new(),
    }
}

/// Shows or hides the side panel and its splitter, keeping the remembered width.
pub fn set_visible(ui: &mut Ui<Msg>, side: &QuestSide, visible: bool) {
    if ui[side.panel].is_visible() != visible {
        ui[side.panel].set_visible(visible);
        ui[side.splitter].set_visible(visible);
    }
}

/// Updates the state list and the Used in This Quest tree from the current analysis.
pub fn sync(
    ui: &mut Ui<Msg>,
    side: &mut QuestSide,
    dialect: eostudio_quest::Dialect,
    analysis: &Analysis,
    env: &QuestEnvView<'_>,
    occurrences: &[RefOccurrence],
) {
    sync_states(ui, side, dialect, analysis);
    sync_used(ui, side, env, occurrences);
}

fn sync_states(
    ui: &mut Ui<Msg>,
    side: &mut QuestSide,
    dialect: eostudio_quest::Dialect,
    analysis: &Analysis,
) {
    let rows: Vec<QuestStateRow> = analysis
        .ast()
        .states
        .iter()
        .filter(|state| !state.name.is_empty())
        .map(|state| QuestStateRow {
            name: state.name.clone(),
            span: state.name_span,
        })
        .collect();
    let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
    if names != side.state_names {
        side.state_names = names.clone();
        let shared = Arc::new(names);
        let count = shared.len();
        let rows_for_list = shared;
        ui[side.states_list].set_virtual_rows(count, move |row| {
            let label = rows_for_list.get(row).cloned().unwrap_or_default();
            ListItem::new(label)
        });
    }
    side.states = rows;
    let key = side
        .current_state
        .as_deref()
        .map(|name| dialect.state_key(name));
    let selected = key.and_then(|key| {
        side.states
            .iter()
            .position(|row| dialect.state_key(&row.name) == key)
    });
    if ui[side.states_list].selected() != selected {
        ui[side.states_list].set_selected(selected);
    }
    refresh_layout(ui, side);
}

/// Sizes the states group to its rows (up to a third of the panel) and fills the list width.
/// The rest of the panel is left to "Used in This Quest".
pub fn refresh_layout(ui: &mut Ui<Msg>, side: &mut QuestSide) {
    let Some(panel_rect) = ui.widget_rect(side.panel) else {
        return;
    };
    if panel_rect.height <= 0 || !ui[side.panel].is_visible() {
        return;
    }
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0);
    let text_height = ui.text_size("0", false).height.max(1);
    let row_height = crate::list_style::TEXT_ROW_HEIGHT;
    let rows = side.states.len().max(1) as i32;
    let chrome = text_height + 4;
    let desired_list = rows * row_height + 2 * border;
    let desired = chrome + desired_list;
    let max_height = (panel_rect.height / 3).max(chrome + row_height + 2 * border);
    let height = desired.min(max_height);
    let list_height = (height - chrome).max(0);
    let scrolls = desired_list > list_height;
    let width = panel_rect.width.max(120);
    ui[side.states_group].set_bounds(0, 0, width, height);
    let list_width = (width - 4).max(0);
    let usable = (list_width
        - 2 * border
        - if scrolls {
            metrics.scrollbar_size.max(0)
        } else {
            0
        })
    .max(120);
    ui[side.states_list].set_column_width(0, usable);
}

fn sync_used(
    ui: &mut Ui<Msg>,
    side: &mut QuestSide,
    env: &QuestEnvView<'_>,
    occurrences: &[RefOccurrence],
) {
    // Remember which nodes were expanded before rebuilding.
    for (node, info) in &side.nodes {
        let expanded = ui[side.used_tree].is_expanded(*node);
        side.expansion.insert(info.stable_key(), expanded);
    }
    side.nodes.clear();
    side.records.clear();

    // Group occurrences by kind and key, preserving the kind order. The kind name keeps
    // kinds that share an order bucket apart.
    let mut by_kind: BTreeMap<(usize, &'static str), BTreeMap<String, Vec<&RefOccurrence>>> =
        BTreeMap::new();
    for occurrence in occurrences {
        by_kind
            .entry((refs::kind_order(occurrence.kind), occurrence.kind.name()))
            .or_default()
            .entry(occurrence.key.clone())
            .or_default()
            .push(occurrence);
    }

    let tree = side.used_tree;
    ui[tree].clear();
    let mut images = ImageList::new(16, 16);
    let mut generic_images: HashMap<&'static str, usize> = HashMap::new();

    if by_kind.is_empty() {
        let node = ui[tree].add_root(TreeNode::new("No references in this quest").dimmed(true));
        let _ = node;
        ui[tree].set_images(images);
        return;
    }

    let mut group_nodes: Vec<(usize, String, RefKind)> = Vec::new();
    for ((order, _), keys) in &by_kind {
        let kind = keys
            .values()
            .next()
            .and_then(|list| list.first())
            .map(|occurrence| occurrence.kind);
        let Some(kind) = kind else {
            continue;
        };
        let order = *order;
        group_nodes.push((order, refs::kind_plural(kind), kind));
    }
    group_nodes.sort_by_key(|(order, _, _)| *order);

    let mut tree_nodes: Vec<(String, NodeId, bool)> = Vec::new();
    for (order, group_caption, kind) in group_nodes {
        let generic = match generic_images.get(kind.name()) {
            Some(index) => *index,
            None => {
                let image = env.icon(kind, "");
                let index = images.push(image);
                generic_images.insert(kind.name(), index);
                index
            }
        };
        let group_key = format!("group:{}", kind.name());
        let group_node = ui[tree].add_root(
            TreeNode::new(group_caption)
                .key(&group_key)
                .image(generic)
                .has_children(true),
        );
        side.nodes.insert(group_node, UsedNode::Group(kind));
        tree_nodes.push((group_key.clone(), group_node, true));

        let Some(keys) = by_kind.get(&(order, kind.name())) else {
            continue;
        };
        let mut records: Vec<(bool, String, String, Vec<&RefOccurrence>)> = keys
            .iter()
            .filter_map(|(key, list)| {
                let first = list.first()?;
                let known = first.resolved;
                let display = first.display.clone().unwrap_or_else(|| key.clone());
                Some((known, display, key.clone(), list.clone()))
            })
            .collect();
        records.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.to_lowercase().cmp(&right.1.to_lowercase()))
                .then_with(|| left.2.cmp(&right.2))
        });
        for (known, display, key, list) in records {
            let mut places: Vec<UsePlace> = list
                .iter()
                .map(|occurrence| UsePlace {
                    span: occurrence.span,
                    state: occurrence.state.clone(),
                    line: occurrence.line,
                })
                .collect();
            places.sort_by_key(|place| place.span.start);
            side.records.push(UsedRecordSummary {
                kind,
                key: key.clone(),
                display: display.clone(),
                known,
                uses: places.len(),
            });
            let icon = images.push(env.icon(kind, &key));
            let count = places.len();
            let duplicate = if known {
                eostudio_core::keys::Key::new(key.clone())
                    .ok()
                    .and_then(|key| {
                        crate::display::duplicate_detail_for(
                            env.project(),
                            super::env::table_for_kind(kind),
                            &key,
                        )
                    })
            } else {
                None
            };
            let caption = if known {
                match duplicate {
                    Some(detail) => format!("{display} \u{2014} {detail}"),
                    None => display.clone(),
                }
            } else {
                format!("{key} (missing)")
            };
            let detail = format!("{count} {}", if count == 1 { "use" } else { "uses" });
            let record_key = format!("record:{}:{key}", kind.name());
            let record_node = ui[tree].add_child(
                group_node,
                TreeNode::new(caption.clone())
                    .key(&record_key)
                    .detail(detail)
                    .image(icon)
                    .has_children(true)
                    .dimmed(!known)
                    .hint(if known {
                        format!(
                            "{} · {} {}",
                            caption,
                            count,
                            if count == 1 { "use" } else { "uses" }
                        )
                    } else {
                        format!(
                            "Unknown {}. Choose a record to replace it.",
                            refs::kind_singular(kind).to_lowercase()
                        )
                    }),
            );
            if let Some(record_node) = record_node {
                side.nodes.insert(
                    record_node,
                    UsedNode::Record {
                        kind,
                        key: key.clone(),
                        display: display.clone(),
                        places: places.clone(),
                    },
                );
                tree_nodes.push((record_key, record_node, false));
                for place in places {
                    let state_label = if place.state.trim().is_empty() {
                        "Main".to_owned()
                    } else {
                        place.state.clone()
                    };
                    let use_key = format!("use:{}:{key}:{}", kind.name(), place.span.start);
                    let use_node = ui[tree].add_child(
                        record_node,
                        TreeNode::new(format!("{state_label} \u{00b7} line {}", place.line))
                            .key(&use_key)
                            .image(icon),
                    );
                    if let Some(use_node) = use_node {
                        side.nodes.insert(
                            use_node,
                            UsedNode::Use {
                                kind,
                                key: key.clone(),
                                display: display.clone(),
                                span: place.span,
                                state: place.state.clone(),
                                line: place.line,
                            },
                        );
                    }
                }
            }
        }
    }
    ui[tree].set_images(images);
    for (key, node, is_group) in tree_nodes {
        let expanded = side.expansion.get(&key).copied().unwrap_or(is_group);
        if expanded {
            ui[tree].expand(node);
        } else {
            ui[tree].collapse(node);
        }
    }
}

/// Marks the state containing `byte` in the states list.
pub fn update_caret_state(
    ui: &mut Ui<Msg>,
    side: &mut QuestSide,
    dialect: eostudio_quest::Dialect,
    analysis: &Analysis,
    byte: usize,
) {
    let byte = byte.min(analysis.source().len());
    let current = analysis
        .ast()
        .states
        .iter()
        .find(|state| state.span.start <= byte && byte <= state.span.end.max(state.span.start))
        .filter(|state| !state.name.is_empty())
        .map(|state| state.name.clone());
    if side.current_state == current {
        return;
    }
    side.current_state = current;
    let selected = side.current_state.as_deref().and_then(|name| {
        let key = dialect.state_key(name);
        side.states
            .iter()
            .position(|row| dialect.state_key(&row.name) == key)
    });
    if ui[side.states_list].selected() != selected {
        ui[side.states_list].set_selected(selected);
    }
}

/// Rebuilds the Used in This Quest context menu for a node.
pub fn context_menu(
    ui: &mut Ui<Msg>,
    form: bevel::FormId,
    doc_key: &crate::documents::DocKey,
    node: NodeId,
    point: bevel::Point,
    info: Option<&UsedNode>,
) {
    let Some(info) = info else {
        return;
    };
    let Some((_, _, display)) = info.record() else {
        return;
    };
    let menu = bevel::Menu::new()
        .item(
            bevel::MenuItem::new("&Open").on_click(Msg::Quest(QuestMsg::UsedAction {
                doc: doc_key.clone(),
                node,
                action: UsedRefAction::Open,
            })),
        )
        .item(
            bevel::MenuItem::new("&Replace Everywhere in This Quest\u{2026}").on_click(Msg::Quest(
                QuestMsg::UsedAction {
                    doc: doc_key.clone(),
                    node,
                    action: UsedRefAction::ReplaceAll,
                },
            )),
        )
        .separator()
        .item(
            bevel::MenuItem::new("Copy &Name").on_click(Msg::Quest(QuestMsg::UsedAction {
                doc: doc_key.clone(),
                node,
                action: UsedRefAction::CopyName,
            })),
        );
    let _ = display;
    ui.popup_menu(form, menu, point);
}
