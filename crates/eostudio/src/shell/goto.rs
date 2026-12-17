//! "Go to anything" (Ctrl+,): a bevel PickList popup over every record and map (M3 A6).

use bevel::{Handle, Image, PickList, PickRow, Point, Ui};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, record_icon};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::Value;
use eostudio_core::schema::Role;

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{GotoMsg, Msg};
use crate::shell::status;

const PICK_WIDTH: i32 = 460;
const PICK_ROWS: usize = 10;
const MAX_ICON_REQUESTS: usize = 80;

/// One searchable entry in the Go to picker.
#[derive(Debug, Clone)]
pub struct GotoEntry {
    pub doc: DocKey,
    pub text: String,
    pub detail: String,
    pub thumb: Option<ThumbKey>,
    pub fallback: Image,
    pub lower_name: String,
    pub lower_key: String,
    pub id: Option<u32>,
    pub id_digits: String,
}

/// App-side state of the Go to picker.
pub struct GotoState {
    pub pick: Handle<PickList<Msg>>,
    pub entries: Vec<GotoEntry>,
    /// Indices into `entries` currently shown in the picker, in ranked order.
    pub shown: Vec<usize>,
    pub filter: String,
    pub pending_thumbs: Vec<ThumbKey>,
    pub open: bool,
    pub last_filter_us: u128,
    pub last_open_us: u128,
}

impl GotoState {
    pub fn new(pick: Handle<PickList<Msg>>) -> Self {
        Self {
            pick,
            entries: Vec::new(),
            shown: Vec::new(),
            filter: String::new(),
            pending_thumbs: Vec::new(),
            open: false,
            last_filter_us: 0,
            last_open_us: 0,
        }
    }
}

/// Builds the PickList controller widget added once to the main form.
pub fn build_pick_list() -> PickList<Msg> {
    PickList::new()
        .width(PICK_WIDTH)
        .visible_rows(PICK_ROWS)
        .image_size(16)
        .on_filter(|text| Msg::Goto(GotoMsg::Filter(text)))
        .on_pick(|index| Msg::Goto(GotoMsg::Pick(index)))
        .on_cancel(Msg::Goto(GotoMsg::Cancel))
}

fn table_title(table: &str) -> &str {
    match table {
        "items" => "Items",
        "npcs" => "NPCs",
        "spells" => "Spells",
        "classes" => "Classes",
        "shops" => "Shops",
        "inns" => "Inns",
        "skill_masters" => "Skill Masters",
        "maps" => "Maps",
        "quests" => "Quests",
        other => other,
    }
}

fn detail_text(title: &str, id: Option<u32>, key: &Key) -> String {
    match id {
        Some(id) => format!("{title} \u{00b7} #{id} \u{00b7} {key}"),
        None => format!("{title} \u{00b7} {key}"),
    }
}

fn record_name(
    project: &Project,
    table: &str,
    key: &Key,
    record: &eostudio_core::record::Record,
) -> String {
    if let Some(schema) = project.schema(table)
        && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
        && let Some(Value::Str(name)) = record.get(&field.name)
        && !name.trim().is_empty()
    {
        return name.clone();
    }
    key.to_string()
}

fn build_entries(project: &Project) -> Vec<GotoEntry> {
    let mut entries = Vec::new();
    for (table, records) in &project.tables {
        let title = table_title(table);
        let lock = project.lock.table(table);
        let mut keys: Vec<&Key> = records.keys().collect();
        keys.sort_by(|left, right| {
            let left_id = lock.and_then(|lock| lock.id_of(left)).unwrap_or(u32::MAX);
            let right_id = lock.and_then(|lock| lock.id_of(right)).unwrap_or(u32::MAX);
            left_id.cmp(&right_id).then_with(|| left.cmp(right))
        });
        let fallback = table_icon(table);
        for key in keys {
            let record = &records[key];
            let id = lock.and_then(|lock| lock.id_of(key));
            let text = record_name(project, table, key, record);
            let detail = detail_text(title, id, key);
            let thumb = record_icon(project, table, record).filter(|thumb| {
                project
                    .graphics
                    .files
                    .get(&thumb.gfx_file)
                    .is_some_and(|gfx| gfx.bitmaps.contains_key(&thumb.resource_id))
            });
            entries.push(GotoEntry {
                doc: DocKey::Record {
                    table: table.clone(),
                    key: key.clone(),
                },
                lower_name: text.to_lowercase(),
                lower_key: key.as_str().to_lowercase(),
                id_digits: id.map(|id| id.to_string()).unwrap_or_default(),
                id,
                text,
                detail,
                thumb,
                fallback: fallback.clone(),
            });
        }
    }

    let lock = project.lock.table("maps");
    let mut map_keys: Vec<&Key> = project.map_documents.keys().collect();
    map_keys.sort_by(|left, right| {
        let left_id = lock.and_then(|lock| lock.id_of(left)).unwrap_or(u32::MAX);
        let right_id = lock.and_then(|lock| lock.id_of(right)).unwrap_or(u32::MAX);
        left_id.cmp(&right_id).then_with(|| left.cmp(right))
    });
    let fallback = table_icon("maps");
    let map_schema = project.map_schema();
    for key in map_keys {
        let map = &project.map_documents[key];
        let id = lock.and_then(|lock| lock.id_of(key));
        let text = map_schema
            .map(|schema| eostudio_core::map_model::map_display_name(key, map, schema))
            .unwrap_or_else(|| key.to_string());
        entries.push(GotoEntry {
            doc: DocKey::Map(key.clone()),
            detail: detail_text("Maps", id, key),
            lower_name: text.to_lowercase(),
            lower_key: key.as_str().to_lowercase(),
            id_digits: id.map(|id| id.to_string()).unwrap_or_default(),
            id,
            text,
            thumb: None,
            fallback: fallback.clone(),
        });
    }
    entries
}

fn match_rank(haystack: &str, needle: &str) -> Option<u8> {
    if haystack == needle {
        Some(0)
    } else if haystack.starts_with(needle) {
        Some(1)
    } else if haystack.contains(needle) {
        Some(2)
    } else {
        None
    }
}

fn entry_rank(entry: &GotoEntry, needle: &str) -> Option<u8> {
    let mut best = match_rank(&entry.lower_name, needle);
    for candidate in [
        match_rank(&entry.lower_key, needle),
        if let Some(id) = entry.id {
            let id_text = if needle.starts_with('#') {
                format!("#{id}")
            } else {
                entry.id_digits.clone()
            };
            match_rank(&id_text, needle)
        } else {
            None
        },
    ]
    .into_iter()
    .flatten()
    {
        best = Some(best.map_or(candidate, |best| best.min(candidate)));
    }
    best
}

fn filter_entries(entries: &[GotoEntry], text: &str) -> Vec<usize> {
    let needle = text.trim().to_lowercase();
    if needle.is_empty() {
        return (0..entries.len()).collect();
    }
    let mut ranked: Vec<(u8, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| entry_rank(entry, &needle).map(|rank| (rank, index)))
        .collect();
    ranked.sort_by_key(|&(rank, index)| (rank, index));
    ranked.into_iter().map(|(_, index)| index).collect()
}

impl App {
    pub(crate) fn goto_project_loaded(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let entries = build_entries(&open.project);
        self.goto_state.entries = entries;
        self.goto_state.shown.clear();
        self.goto_state.filter.clear();
        self.goto_state.pending_thumbs.clear();
        if self.goto_state.open {
            let pick = self.goto_state.pick;
            ui.close_pick_list(pick);
            self.goto_state.open = false;
        }
    }

    pub(crate) fn clear_goto_project(&mut self, ui: &mut Ui<Msg>) {
        self.goto_state.entries.clear();
        self.goto_state.shown.clear();
        self.goto_state.filter.clear();
        self.goto_state.pending_thumbs.clear();
        if self.goto_state.open {
            let pick = self.goto_state.pick;
            ui.close_pick_list(pick);
            self.goto_state.open = false;
        }
    }

    pub(crate) fn open_go_to(&mut self, ui: &mut Ui<Msg>) {
        if self.open.is_none() {
            status::set_message(ui, self.status, "No project open");
            return;
        }
        let start = std::time::Instant::now();
        self.goto_state.filter.clear();
        self.goto_state.pending_thumbs.clear();
        self.goto_state.shown = (0..self.goto_state.entries.len()).collect();
        self.refresh_goto_pick(ui);
        let (x, y) = match (ui.widget_rect(self.dock), ui.form_client_origin(self.form)) {
            (Some(dock), Some(origin)) => {
                let dock_x = dock.x - origin.x;
                let dock_y = dock.y - origin.y;
                (
                    (dock_x + (dock.width - PICK_WIDTH) / 2).max(8),
                    (dock_y + 36).max(8),
                )
            }
            _ => (80, 60),
        };
        let pick = self.goto_state.pick;
        ui.open_pick_list_at(pick, Point::new(x, y));
        self.goto_state.open = true;
        self.goto_state.last_open_us = start.elapsed().as_micros();
    }

    pub(crate) fn handle_goto_message(&mut self, ui: &mut Ui<Msg>, message: GotoMsg) {
        match message {
            GotoMsg::Filter(text) => {
                let start = std::time::Instant::now();
                let shown = filter_entries(&self.goto_state.entries, &text);
                self.goto_state.filter = text;
                self.goto_state.shown = shown;
                self.refresh_goto_pick(ui);
                self.goto_state.last_filter_us = start.elapsed().as_micros();
            }
            GotoMsg::Pick(index) => {
                self.goto_state.open = false;
                let Some(&entry_index) = self.goto_state.shown.get(index) else {
                    return;
                };
                let Some(entry) = self.goto_state.entries.get(entry_index) else {
                    return;
                };
                let doc = entry.doc.clone();
                self.open_document(doc, ui);
            }
            GotoMsg::Cancel => {
                self.goto_state.open = false;
            }
        }
    }

    pub(crate) fn goto_thumb_ready(&mut self, ui: &mut Ui<Msg>, key: &ThumbKey) {
        if let Some(index) = self
            .goto_state
            .pending_thumbs
            .iter()
            .position(|candidate| candidate == key)
        {
            self.goto_state.pending_thumbs.remove(index);
            if self.goto_state.open {
                self.refresh_goto_pick(ui);
            }
        }
    }

    fn refresh_goto_pick(&mut self, ui: &mut Ui<Msg>) {
        let mut rows = Vec::with_capacity(self.goto_state.shown.len());
        let mut pending = Vec::new();
        for (visible_index, &entry_index) in self.goto_state.shown.iter().enumerate() {
            let Some(entry) = self.goto_state.entries.get(entry_index) else {
                continue;
            };
            let mut image = entry.fallback.clone();
            if let Some(thumb) = &entry.thumb {
                if let Some(cached) = self.tree.cached_thumbnail(thumb) {
                    image = cached;
                } else if visible_index < MAX_ICON_REQUESTS {
                    if let Some(cached) = self.tree.request_thumbnail(thumb.clone()) {
                        image = cached;
                    } else if !pending.contains(thumb)
                        && !self.goto_state.pending_thumbs.contains(thumb)
                    {
                        pending.push(thumb.clone());
                    }
                }
            }
            rows.push(
                PickRow::new(entry.text.clone())
                    .detail(entry.detail.clone())
                    .image(image),
            );
        }
        self.goto_state.pending_thumbs.extend(pending);
        let pick = self.goto_state.pick;
        ui[pick].set_rows(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::DocKey;

    fn entry(name: &str, key: &str, id: u32) -> GotoEntry {
        GotoEntry {
            doc: DocKey::Record {
                table: "items".to_owned(),
                key: Key::new(key).unwrap(),
            },
            text: name.to_owned(),
            detail: format!("Items \u{00b7} #{id} \u{00b7} {key}"),
            thumb: None,
            fallback: table_icon("items"),
            lower_name: name.to_lowercase(),
            lower_key: key.to_lowercase(),
            id: Some(id),
            id_digits: id.to_string(),
        }
    }

    #[test]
    fn filter_ranks_exact_prefix_then_substring_by_name_key_and_id() {
        let entries = vec![
            entry("Wooden Protector", "wooden_protector", 56),
            entry("Gold", "gold", 1),
            entry("Wooden Sword", "wooden_sword", 123),
            entry("Iron Sword", "iron_sword", 45),
        ];
        assert_eq!(filter_entries(&entries, "wooden"), [0, 2]);
        assert_eq!(filter_entries(&entries, "sword"), [2, 3]);
        assert_eq!(filter_entries(&entries, "#123"), [2]);
        assert_eq!(filter_entries(&entries, "123"), [2]);
        assert_eq!(filter_entries(&entries, "gold"), [1]);
        assert_eq!(filter_entries(&entries, "wooden_sword"), [2]);
        assert_eq!(filter_entries(&entries, ""), [0, 1, 2, 3]);
    }
}
