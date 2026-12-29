//! Project-wide Find: the query bar, scope options, timer-driven search
//! slices and the grouped Find results panel (M5 task B, DESIGN.md §6.1).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevel::{
    Align, Anchors, Bevel, Canvas, CheckBox, Column, Edit, Handle, Image, ImageList, Label,
    ListGroup, ListItem, ListView, ListViewStyle, Panel, TimerId, Ui,
};
use eostudio::thumbs::{GfxFsSource, ThumbConfig, ThumbKey, ThumbReady, ThumbService, record_icon};
use eostudio_core::edit::FieldPath;
use eostudio_core::project::{Fs, NativeFs, Project};
use eostudio_core::search::{
    SearchGroup, SearchJob, SearchLocation, SearchMatch, SearchQuery, SearchScope,
};

use crate::app::App;
use crate::documents::DocKey;
use crate::editor::record as record_editor;
use crate::msg::{FindMsg, Msg};
use crate::shell::{dock, status};

/// Search slice interval: the UI advances one short slice per timer tick.
pub const FIND_TICK: Duration = Duration::from_millis(10);
/// Time budget for one slice, leaving the event loop responsive on large projects.
pub const FIND_SLICE_BUDGET: Duration = Duration::from_millis(6);

/// Handles to the Find results panel's widgets.
pub struct FindWidgets {
    pub query: Handle<Edit<Msg>>,
    pub match_case: Handle<CheckBox<Msg>>,
    pub whole_word: Handle<CheckBox<Msg>>,
    pub tables: Handle<CheckBox<Msg>>,
    pub maps: Handle<CheckBox<Msg>>,
    pub client_text: Handle<CheckBox<Msg>>,
    pub help: Handle<CheckBox<Msg>>,
    pub status: Handle<Label>,
    pub list: Handle<ListView<Msg>>,
}

/// Generic table icons always present at the start of the results image list.
#[derive(Clone, Copy)]
struct GenericIcons {
    items: usize,
    npcs: usize,
    spells: usize,
    classes: usize,
    shops: usize,
    inns: usize,
    skill_masters: usize,
    drops: usize,
    talk: usize,
    maps: usize,
    quests: usize,
    graphics: usize,
    strings: usize,
    help: usize,
    schemas: usize,
    default: usize,
}

impl GenericIcons {
    fn index(self, table: &str) -> usize {
        match table {
            "items" => self.items,
            "npcs" => self.npcs,
            "spells" => self.spells,
            "classes" => self.classes,
            "shops" => self.shops,
            "inns" => self.inns,
            "skill_masters" => self.skill_masters,
            "drops" => self.drops,
            "talk" => self.talk,
            "maps" => self.maps,
            "quests" => self.quests,
            "graphics" | "gfx" => self.graphics,
            "strings" | "client_strings" => self.strings,
            "help" | "help_pages" => self.help,
            "schemas" | "schema" => self.schemas,
            _ => self.default,
        }
    }
}

fn base_images() -> (ImageList, GenericIcons) {
    let mut images = ImageList::new(16, 16);
    let mut add = |table: &str| images.add(&eostudio::table_icons::table_icon(table));
    let items = add("items");
    let npcs = add("npcs");
    let spells = add("spells");
    let classes = add("classes");
    let shops = add("shops");
    let inns = add("inns");
    let skill_masters = add("skill_masters");
    let drops = add("drops");
    let talk = add("talk");
    let maps = add("maps");
    let quests = add("quests");
    let graphics = add("graphics");
    let strings = add("strings");
    let help = add("help");
    let schemas = add("schemas");
    let default = add("");
    (
        images,
        GenericIcons {
            items,
            npcs,
            spells,
            classes,
            shops,
            inns,
            skill_masters,
            drops,
            talk,
            maps,
            quests,
            graphics,
            strings,
            help,
            schemas,
            default,
        },
    )
}

#[derive(Debug, Clone)]
struct FindRow {
    icon: usize,
    caption: String,
    match_text: String,
    tooltip: String,
}

/// App-side state of the Find results panel.
pub(crate) struct FindState {
    pub(crate) widgets: FindWidgets,
    pub(crate) query: String,
    pub(crate) match_case: bool,
    pub(crate) whole_word: bool,
    pub(crate) include_tables: bool,
    pub(crate) include_maps: bool,
    pub(crate) include_client_text: bool,
    pub(crate) include_help: bool,
    pub(crate) job: Option<SearchJob>,
    pub(crate) timer: Option<TimerId>,
    focus_timer: Option<TimerId>,
    pub(crate) results: Vec<SearchMatch>,
    /// Results being collected for an in-place refresh while the old rows stay shown.
    next_results: Vec<SearchMatch>,
    refreshing: bool,
    anchor: Option<SearchMatch>,
    log_summary: bool,
    /// Item row index (after grouping) to result index.
    pub(crate) view_rows: Vec<usize>,
    pub(crate) current: Option<usize>,
    pub(crate) finished: bool,
    pub(crate) last_ms: u64,
    pub(crate) searched_revision: u64,
    search_started: Option<Instant>,
    pub(crate) images: ImageList,
    generics: GenericIcons,
    pub(crate) thumb_indices: HashMap<ThumbKey, usize>,
    pub(crate) pending: HashSet<ThumbKey>,
    service: Option<ThumbService>,
    group_count: usize,
    panel_width: i32,
    /// Whether results columns use saved user widths instead of derived defaults.
    pub(crate) custom_widths: bool,
}

impl FindState {
    pub(crate) fn new(widgets: FindWidgets) -> Self {
        let (images, generics) = base_images();
        Self {
            widgets,
            query: String::new(),
            match_case: false,
            whole_word: false,
            include_tables: true,
            include_maps: true,
            include_client_text: true,
            include_help: true,
            job: None,
            timer: None,
            focus_timer: None,
            results: Vec::new(),
            next_results: Vec::new(),
            refreshing: false,
            anchor: None,
            log_summary: true,
            view_rows: Vec::new(),
            current: None,
            finished: true,
            last_ms: 0,
            searched_revision: 0,
            search_started: None,
            images,
            generics,
            thumb_indices: HashMap::new(),
            pending: HashSet::new(),
            service: None,
            group_count: 0,
            panel_width: 0,
            custom_widths: false,
        }
    }

    /// Rebuilds the table icons for a new light/dark face, keeping cached
    /// thumbnails, and redraws the result rows.
    pub(crate) fn refresh_theme(&mut self, ui: &mut Ui<Msg>, project: Option<&Project>) {
        let (mut images, generics) = base_images();
        let mut old: Vec<(usize, ThumbKey)> = self
            .thumb_indices
            .iter()
            .map(|(key, index)| (*index, key.clone()))
            .collect();
        old.sort_by_key(|(index, _)| *index);
        let mut new_indices = HashMap::new();
        for (old_index, key) in old {
            if let Some(image) = self.images.get(old_index) {
                let index = images.push(image.clone());
                new_indices.insert(key, index);
            }
        }
        self.images = images;
        self.generics = generics;
        self.thumb_indices = new_indices;
        self.refresh_results(ui, project);
    }

    /// Updates the thumbnail service with new project client drawing tables.
    pub(crate) fn set_client_tables(
        &mut self,
        tables: Arc<eostudio_core::client_tables::ClientTables>,
    ) {
        if let Some(service) = self.service.as_ref() {
            service.set_client_tables(tables);
        }
        self.thumb_indices.clear();
        self.pending.clear();
    }

    #[cfg(test)]
    pub(crate) fn pending_count(&self) -> usize {
        self.pending.len()
    }

    #[cfg(test)]
    pub(crate) fn is_searching(&self) -> bool {
        self.job.is_some()
    }

    /// Resets the panel's state when a project is loaded or closed.
    fn reset(&mut self, ui: &mut Ui<Msg>, service: Option<ThumbService>) {
        let (images, generics) = base_images();
        self.images = images;
        self.generics = generics;
        self.thumb_indices.clear();
        self.pending.clear();
        self.service = service;
        self.query.clear();
        self.match_case = false;
        self.whole_word = false;
        self.include_tables = true;
        self.include_maps = true;
        self.include_client_text = true;
        self.include_help = true;
        self.job = None;
        if let Some(timer) = self.focus_timer.take() {
            ui.kill_timer(timer);
        }
        self.results.clear();
        self.next_results.clear();
        self.refreshing = false;
        self.anchor = None;
        self.log_summary = true;
        self.view_rows.clear();
        self.current = None;
        self.finished = true;
        self.last_ms = 0;
        self.searched_revision = 0;
        self.search_started = None;
        self.group_count = 0;
        self.panel_width = 0;
        let widgets = &self.widgets;
        ui[widgets.query].set_text("");
        ui[widgets.match_case].set_checked(false);
        ui[widgets.whole_word].set_checked(false);
        ui[widgets.tables].set_checked(true);
        ui[widgets.maps].set_checked(true);
        ui[widgets.client_text].set_checked(true);
        ui[widgets.help].set_checked(true);
        self.refresh_results(ui, None);
    }

    fn add_thumbnail(&mut self, key: ThumbKey, image: Image) {
        if self.thumb_indices.contains_key(&key) {
            return;
        }
        let index = self.images.push(image);
        self.thumb_indices.insert(key, index);
    }

    fn thumb_index(&mut self, key: ThumbKey) -> Option<usize> {
        if let Some(&index) = self.thumb_indices.get(&key) {
            return Some(index);
        }
        if let Some(service) = &self.service {
            if let Some(image) = service.request(key.clone()) {
                let index = self.images.push(image);
                self.thumb_indices.insert(key, index);
                return Some(index);
            }
            self.pending.insert(key);
        }
        None
    }

    fn icon_for(&mut self, project: &Project, m: &SearchMatch) -> usize {
        match &m.location {
            SearchLocation::Record { table, key, .. } => {
                let record = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(key));
                if let Some(record) = record
                    && let Some(mut thumb) = record_icon(project, table, record)
                    && project
                        .graphics
                        .files
                        .get(&thumb.gfx_file)
                        .is_some_and(|gfx| gfx.bitmaps.contains_key(&thumb.resource_id))
                {
                    thumb.size = eostudio::thumbs::ThumbSize::Small16;
                    if let Some(index) = self.thumb_index(thumb) {
                        return index;
                    }
                }
                self.generics.index(table)
            }
            SearchLocation::Attached {
                table,
                owner_key,
                index,
                ..
            } => {
                let record = project
                    .attached
                    .get(table)
                    .and_then(|by_owner| by_owner.get(owner_key))
                    .and_then(|records| records.get(*index));
                if let Some(record) = record
                    && let Some(mut thumb) = record_icon(project, table, record)
                    && project
                        .graphics
                        .files
                        .get(&thumb.gfx_file)
                        .is_some_and(|gfx| gfx.bitmaps.contains_key(&thumb.resource_id))
                {
                    thumb.size = eostudio::thumbs::ThumbSize::Small16;
                    if let Some(index) = self.thumb_index(thumb) {
                        return index;
                    }
                }
                self.generics.index(table)
            }
            SearchLocation::Map { .. } => self.generics.maps,
            SearchLocation::ClientText { .. } => self.generics.strings,
            SearchLocation::HelpPage { .. } => self.generics.help,
            SearchLocation::Quest { .. } => self.generics.quests,
        }
    }

    /// Rebuilds the grouped result rows and status label from `self.results`.
    pub(crate) fn refresh_results(&mut self, ui: &mut Ui<Msg>, project: Option<&Project>) {
        let list = self.widgets.list;
        let width = if self.panel_width > 0 {
            self.panel_width
        } else {
            ui.widget_rect(list).map_or(842, |rect| rect.width)
        };
        let Some(project) = project else {
            if !self.custom_widths {
                let usable = crate::list_style::report_usable_width(ui, list, width, 0);
                for (index, width) in find_column_widths(usable).into_iter().enumerate() {
                    ui[list].set_column_width(index, width);
                }
            }
            self.view_rows.clear();
            self.group_count = 0;
            ui[list].set_virtual_rows(0, |_| ListItem::new(""));
            ui[list].set_groups([]);
            self.update_status(ui);
            return;
        };
        let mut grouped: Vec<(SearchGroup, Vec<usize>)> = Vec::new();
        for (index, m) in self.results.iter().enumerate() {
            let group = m.group();
            if let Some((_, indices)) = grouped.iter_mut().find(|(g, _)| *g == group) {
                indices.push(index);
            } else {
                grouped.push((group, vec![index]));
            }
        }
        let mut rows: Vec<FindRow> = Vec::with_capacity(self.results.len());
        let mut view_rows: Vec<usize> = Vec::with_capacity(self.results.len());
        let mut groups: Vec<ListGroup> = Vec::new();
        for (group, indices) in grouped {
            let count = indices.len();
            for result_index in indices {
                let m = self.results[result_index].clone();
                let icon = self.icon_for(project, &m);
                let caption = crate::display::find_caption(project, &m);
                let display_match = crate::display::find_match_text(&m);
                let match_text = if display_match == m.text {
                    highlight_snippet(&m.text, &m.ranges)
                } else {
                    display_match.clone()
                };
                let tooltip = crate::display::find_tooltip(project, &m, &caption, &match_text);
                rows.push(FindRow {
                    icon,
                    caption,
                    match_text,
                    tooltip,
                });
                view_rows.push(result_index);
            }
            groups.push(ListGroup::new(format!("{} ({count})", group_title(&group))).items(count));
        }
        self.group_count = groups.len();
        self.view_rows = view_rows;
        let count = rows.len();
        if !self.custom_widths {
            let usable =
                crate::list_style::report_usable_width(ui, list, width, count + self.group_count);
            for (index, width) in find_column_widths(usable).into_iter().enumerate() {
                ui[list].set_column_width(index, width);
            }
        }
        let rows = Arc::new(rows);
        let closure_rows = rows.clone();
        ui[list].set_images(self.images.clone());
        ui[list].set_virtual_rows(count, move |row| {
            let Some(entry) = closure_rows.get(row) else {
                return ListItem::new("");
            };
            ListItem::new(entry.caption.clone())
                .image(entry.icon)
                .subitem(entry.match_text.clone())
                .hint(entry.tooltip.clone())
        });
        ui[list].set_groups(groups);
        if let Some(current) = self.current.filter(|row| *row < count) {
            ui[list].select(Some(current));
        } else if count > 0 {
            ui[list].select(Some(0));
        } else {
            ui[list].select(None);
        }
        self.update_status(ui);
    }

    fn update_status(&self, ui: &mut Ui<Msg>) {
        let label = self.widgets.status;
        let text = if self.query.is_empty() {
            "Type to search records, maps, text and help".to_owned()
        } else if !self.finished {
            let total = self.results.len();
            format!(
                "Searching\u{2026} {total} result{}",
                if total == 1 { "" } else { "s" }
            )
        } else if self.results.is_empty() {
            "No results".to_owned()
        } else {
            let total = self.results.len();
            let groups = self.group_count;
            format!(
                "{total} result{} in {groups} group{}",
                if total == 1 { "" } else { "s" },
                if groups == 1 { "" } else { "s" },
            )
        };
        ui[label].set_caption(text);
    }
}

/// Builds the Find results panel body: a query/options bar above the results
/// report list.
pub fn build_panel(ui: &mut Ui<Msg>, body: Handle<Panel>) -> FindWidgets {
    let row = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, 54),
    );
    let query = ui.add(
        row,
        Edit::new("")
            .placeholder("Search the project")
            .accessible_name("Find")
            .bounds(6, 4, 190, 22)
            .on_change(|text| Msg::Find(FindMsg::QueryChanged(text))),
    );
    let match_case = ui.add(
        row,
        CheckBox::new("Match &Case")
            .bounds(204, 8, 86, 17)
            .on_change(|on| Msg::Find(FindMsg::SetMatchCase(on))),
    );
    let whole_word = ui.add(
        row,
        CheckBox::new("&Whole Word")
            .bounds(296, 8, 92, 17)
            .on_change(|on| Msg::Find(FindMsg::SetWholeWord(on))),
    );
    let tables = ui.add(
        row,
        CheckBox::new("&Records")
            .bounds(6, 34, 62, 17)
            .checked(true)
            .on_change(|on| Msg::Find(FindMsg::SetTables(on))),
    );
    let maps = ui.add(
        row,
        CheckBox::new("&Maps")
            .bounds(70, 34, 54, 17)
            .checked(true)
            .on_change(|on| Msg::Find(FindMsg::SetMaps(on))),
    );
    let client_text = ui.add(
        row,
        CheckBox::new("&Strings")
            .bounds(126, 34, 64, 17)
            .checked(true)
            .on_change(|on| Msg::Find(FindMsg::SetClientText(on))),
    );
    let help = ui.add(
        row,
        CheckBox::new("&Help")
            .bounds(192, 34, 48, 17)
            .checked(true)
            .on_change(|on| Msg::Find(FindMsg::SetHelp(on))),
    );
    let status = ui.add(
        row,
        Label::new("Type to search records, maps, text and help")
            .auto_size(false)
            .anchors(Anchors::LEFT | Anchors::TOP | Anchors::RIGHT)
            .bounds(396, 8, 300, 16)
            .show_accel_char(false),
    );
    ui.add(
        body,
        Canvas::new()
            .align(Align::Client)
            .on_resize(|size| Msg::Find(FindMsg::PanelResized(size.width))),
    );
    let (initial_images, _) = base_images();
    let list = ui.add(
        body,
        ListView::new()
            .accessible_name("Find results")
            .style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .images(initial_images)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .align(Align::Client)
            .column(Column::new("Result").width(340))
            .column(Column::new("Match").width(480))
            .virtual_rows(0, |_| ListItem::new(""))
            .on_click(|row| Msg::Find(FindMsg::Preview(row)))
            .on_activate(|row| Msg::Find(FindMsg::Activate(row))),
    );
    FindWidgets {
        query,
        match_case,
        whole_word,
        tables,
        maps,
        client_text,
        help,
        status,
        list,
    }
}

fn find_column_widths(usable: i32) -> [i32; 2] {
    let available = usable.max(260);
    let result = ((available * 42) / 100).clamp(190, 380);
    let matched = (available - result).max(160);
    [result, matched]
}

fn group_title(group: &SearchGroup) -> String {
    match group {
        SearchGroup::Table(table) => table_title(table),
        SearchGroup::Map => "Maps".to_owned(),
        SearchGroup::ClientText => "Client Strings".to_owned(),
        SearchGroup::Help => "Help Pages".to_owned(),
        SearchGroup::Quest => "Quests".to_owned(),
    }
}

fn table_title(table: &str) -> String {
    crate::display::table_title(table)
}

/// A short plain-text snippet around the first match (the match is shown as-is;
/// report-style `ListView` rows have no per-substring styling).
fn highlight_snippet(text: &str, ranges: &[Range<usize>]) -> String {
    let Some(first) = ranges.first() else {
        return text.replace('\n', " ");
    };
    let last = ranges.last().unwrap_or(first);
    let window_start = clamp_start(text, first.start, 36);
    let window_end = clamp_end(text, last.end, 90);
    let mut out = String::new();
    if window_start > 0 {
        out.push('\u{2026}');
    }
    let mut cursor = window_start;
    for range in ranges {
        let start = range.start.max(window_start).max(cursor);
        let end = range.end.min(window_end);
        if start >= end {
            continue;
        }
        if start > cursor {
            out.push_str(&text[cursor..start]);
        }
        out.push_str(&text[start..end]);
        cursor = end;
    }
    if cursor < window_end {
        out.push_str(&text[cursor..window_end]);
    }
    if window_end < text.len() {
        out.push('\u{2026}');
    }
    out.replace('\n', " ")
}

fn clamp_start(text: &str, byte: usize, chars_back: usize) -> usize {
    let mut pos = byte.min(text.len());
    for _ in 0..chars_back {
        if pos == 0 {
            break;
        }
        pos -= 1;
        while pos > 0 && !text.is_char_boundary(pos) {
            pos -= 1;
        }
    }
    pos
}

fn clamp_end(text: &str, byte: usize, chars_forward: usize) -> usize {
    let mut pos = byte.min(text.len());
    while pos < text.len() && !text.is_char_boundary(pos) {
        pos += 1;
    }
    for _ in 0..chars_forward {
        if pos >= text.len() {
            break;
        }
        match text[pos..].chars().next() {
            Some(ch) => pos += ch.len_utf8(),
            None => break,
        }
    }
    pos
}

pub(crate) fn line_char_range(text: &str, line: u32) -> (usize, usize) {
    let target = line.max(1) as usize;
    let mut current = 1usize;
    let mut line_start = 0usize;
    let mut char_index = 0usize;
    for ch in text.chars() {
        if ch == '\n' {
            if current == target {
                return (line_start, char_index);
            }
            current += 1;
            line_start = char_index + 1;
        }
        char_index += 1;
    }
    if current == target {
        (line_start, char_index)
    } else {
        (char_index, char_index)
    }
}

impl App {
    /// Creates a fresh thumbnail service for the loaded project and clears the
    /// previous project's results.
    pub(crate) fn find_project_loaded(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        let tracker = open.project.seen_content_tracker();
        let fs: Arc<dyn Fs> = Arc::new(NativeFs);
        let source = Arc::new(
            GfxFsSource::new(fs, root)
                .with_content_tracker(tracker)
                .with_client_tables(Arc::new(open.project.client_tables.clone())),
        );
        let service = ThumbService::new(
            source,
            ui.sender(),
            |ready| Msg::Find(FindMsg::ThumbReady(ready)),
            ThumbConfig::default(),
        )
        .ok();
        self.stop_find_timer(ui);
        if let Some(job) = self.find.job.as_mut() {
            job.cancel();
        }
        self.find.reset(ui, service);
        crate::shell::badges::update_find(self, ui);
    }

    /// Clears the Find panel when the project closes.
    pub(crate) fn find_project_closed(&mut self, ui: &mut Ui<Msg>) {
        self.stop_find_timer(ui);
        if let Some(job) = self.find.job.as_mut() {
            job.cancel();
        }
        self.find.reset(ui, None);
        crate::shell::badges::update_find(self, ui);
    }

    /// Refreshes Find in place when a project mutation changes names or records:
    /// the old rows stay visible until the new results are ready, then the current
    /// match is found again by its location.
    pub(crate) fn find_project_revision_changed(&mut self, ui: &mut Ui<Msg>) {
        let Some(project) = self.open.as_ref().map(|open| open.project.as_ref()) else {
            return;
        };
        if self.find.query.is_empty()
            || self.find.refreshing
            || self.find.searched_revision == project.revision()
        {
            return;
        }
        self.refresh_find_in_place(ui);
    }

    fn stop_find_timer(&mut self, ui: &mut Ui<Msg>) {
        if let Some(timer) = self.find.timer.take() {
            ui.kill_timer(timer);
        }
        self.find.job = None;
    }

    /// Opens (or reveals) the Find results panel and focuses the query box.
    pub(crate) fn open_find(&mut self, ui: &mut Ui<Msg>) {
        if self.open.is_none() {
            status::set_message(ui, self.status, "Open a project to find");
            return;
        }
        ui.show_panel(self.find_panel);
        ui.activate_panel(self.find_panel);
        let find_height = dock::bottom_panel_height(ui, self.dock, 25, 150, 230);
        if ui
            .dock_layout(self.dock)
            .is_some_and(|layout| layout.sizes.bottom < find_height)
        {
            dock::set_bottom_height(ui, self.dock, find_height);
        }
        let query = self.find.widgets.query;
        if let Some(timer) = self.find.focus_timer.take() {
            ui.kill_timer(timer);
        }
        ui.focus(query);
        if ui.focused() == Some(query.id()) {
            ui[query].select_all();
        } else {
            // The dock host applies active-tab visibility on its next layout, so
            // retry on the next timer tick (after that frame) to focus the query
            // box without leaving it hidden behind the other bottom tabs.
            self.find.focus_timer =
                Some(ui.set_timer(Duration::from_millis(10), Msg::Find(FindMsg::FocusQuery)));
        }
        self.persist_layout(ui);
    }

    /// Goes to the next (or previous) Find result, wrapping around.
    pub(crate) fn find_next(&mut self, ui: &mut Ui<Msg>, forward: bool) {
        let count = self.find.results.len();
        if count == 0 {
            status::set_message(
                ui,
                self.status,
                if self.open.is_none() {
                    "Open a project to find"
                } else {
                    "No find results"
                },
            );
            return;
        }
        let target = match (self.find.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(current), true) => (current + 1) % count,
            (Some(current), false) => (current + count - 1) % count,
        };
        self.activate_find_row(ui, target);
    }

    pub(crate) fn handle_find(&mut self, ui: &mut Ui<Msg>, message: FindMsg) {
        match message {
            FindMsg::QueryChanged(text) => {
                self.find.query = text;
                self.restart_find(ui);
            }
            FindMsg::SetMatchCase(on) => {
                self.find.match_case = on;
                self.restart_find(ui);
            }
            FindMsg::SetWholeWord(on) => {
                self.find.whole_word = on;
                self.restart_find(ui);
            }
            FindMsg::SetTables(on) => {
                self.find.include_tables = on;
                self.restart_find(ui);
            }
            FindMsg::SetMaps(on) => {
                self.find.include_maps = on;
                self.restart_find(ui);
            }
            FindMsg::SetClientText(on) => {
                self.find.include_client_text = on;
                self.restart_find(ui);
            }
            FindMsg::SetHelp(on) => {
                self.find.include_help = on;
                self.restart_find(ui);
            }
            FindMsg::Slice => self.find_slice(ui),
            FindMsg::FocusQuery => self.focus_find_query(ui),
            FindMsg::PanelResized(width) => {
                self.find.panel_width = width;
                if !self.find.custom_widths {
                    let list = self.find.widgets.list;
                    let rows = self.find.results.len() + self.find.group_count;
                    let usable = crate::list_style::report_usable_width(ui, list, width, rows);
                    for (index, width) in find_column_widths(usable).into_iter().enumerate() {
                        ui[list].set_column_width(index, width);
                    }
                }
            }
            FindMsg::Activate(row) => self.activate_find_row_mode(ui, row, false),
            FindMsg::Preview(row) => {
                self.activate_find_row_mode(ui, row, true);
                // Previewing from a single click keeps keyboard focus in the results list.
                ui.focus(self.find.widgets.list);
            }
            FindMsg::ThumbReady(ready) => self.find_thumb_ready(ui, ready),
        }
    }

    fn focus_find_query(&mut self, ui: &mut Ui<Msg>) {
        if let Some(timer) = self.find.focus_timer.take() {
            ui.kill_timer(timer);
        }
        let query = self.find.widgets.query;
        ui.activate_panel(self.find_panel);
        ui.focus(query);
        ui[query].select_all();
    }

    fn find_query_for(&self, project: &Project) -> SearchQuery {
        let mut scope = SearchScope {
            tables: Default::default(),
            maps: self.find.include_maps,
            client_text: self.find.include_client_text,
            help: self.find.include_help,
            quests: self.find.include_tables,
        };
        if self.find.include_tables {
            scope.tables = project.schemas.keys().cloned().collect();
        }
        SearchQuery {
            text: self.find.query.clone(),
            match_case: self.find.match_case,
            whole_word: self.find.whole_word,
            scope,
        }
    }

    fn refresh_find_in_place(&mut self, ui: &mut Ui<Msg>) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if self.find.query.is_empty() {
            return;
        }
        if !self.find.refreshing {
            self.find.anchor = self
                .find
                .current
                .and_then(|row| self.find.view_rows.get(row).copied())
                .and_then(|result_index| self.find.results.get(result_index))
                .cloned();
        }
        self.stop_find_timer(ui);
        let query = self.find_query_for(&project);
        self.find.next_results.clear();
        self.find.refreshing = true;
        self.find.log_summary = false;
        self.find.last_ms = 0;
        self.find.finished = false;
        self.find.search_started = Some(Instant::now());
        self.find.searched_revision = project.revision();
        if query.text.is_empty() || query.scope.is_empty() {
            self.find.finished = true;
            self.find.refreshing = false;
        } else {
            self.find.job = Some(SearchJob::new(&project, query));
            self.find.timer = Some(ui.set_timer(FIND_TICK, Msg::Find(FindMsg::Slice)));
        }
        self.find.update_status(ui);
    }

    fn restart_find(&mut self, ui: &mut Ui<Msg>) {
        self.stop_find_timer(ui);
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            self.find.refresh_results(ui, None);
            crate::shell::badges::update_find(self, ui);
            return;
        };
        let query = self.find_query_for(&project);
        self.find.results.clear();
        self.find.next_results.clear();
        self.find.refreshing = false;
        self.find.anchor = None;
        self.find.log_summary = true;
        self.find.view_rows.clear();
        self.find.current = None;
        self.find.last_ms = 0;
        self.find.job = None;
        if query.text.is_empty() || query.scope.is_empty() {
            self.find.finished = true;
            self.find.refresh_results(ui, Some(&project));
            crate::shell::badges::update_find(self, ui);
            return;
        }
        self.find.finished = false;
        self.find.search_started = Some(Instant::now());
        self.find.searched_revision = project.revision();
        self.find.job = Some(SearchJob::new(&project, query));
        self.find.refresh_results(ui, Some(&project));
        crate::shell::badges::update_find(self, ui);
        self.find.timer = Some(ui.set_timer(FIND_TICK, Msg::Find(FindMsg::Slice)));
    }

    fn find_slice(&mut self, ui: &mut Ui<Msg>) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            self.stop_find_timer(ui);
            self.find.finished = true;
            self.find.refreshing = false;
            self.find.refresh_results(ui, None);
            crate::shell::badges::update_find(self, ui);
            return;
        };
        if self.find.searched_revision != 0 && project.revision() != self.find.searched_revision {
            self.refresh_find_in_place(ui);
            return;
        }
        let start = Instant::now();
        let mut done = false;
        let mut added = false;
        let refreshing = self.find.refreshing;
        let mut job = self.find.job.take();
        {
            let buffer = if refreshing {
                &mut self.find.next_results
            } else {
                &mut self.find.results
            };
            if let Some(job_ref) = job.as_mut() {
                loop {
                    if job_ref.is_done() {
                        done = true;
                        break;
                    }
                    match job_ref.step(&project) {
                        Some(matches) => {
                            if !matches.is_empty() {
                                added = true;
                                buffer.extend(matches);
                            }
                        }
                        None => {
                            done = true;
                            break;
                        }
                    }
                    if job_ref.is_done() {
                        done = true;
                        break;
                    }
                    if start.elapsed() >= FIND_SLICE_BUDGET {
                        break;
                    }
                }
            } else {
                done = true;
            }
        }
        if done {
            self.find.job = None;
            self.find.finished = true;
            self.find.last_ms = self.find.search_started.map_or(0, |started| {
                started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
            });
            let was_refreshing = self.find.refreshing;
            self.find.refreshing = false;
            self.stop_find_timer(ui);
            if was_refreshing {
                std::mem::swap(&mut self.find.results, &mut self.find.next_results);
                self.find.next_results.clear();
                let anchor = self.find.anchor.take();
                self.find.current = None;
                self.find.refresh_results(ui, Some(&project));
                crate::shell::badges::update_find(self, ui);
                if let Some(anchor) = anchor
                    && let Some(row) = self
                        .find
                        .view_rows
                        .iter()
                        .position(|&index| {
                            self.find.results.get(index).is_some_and(|found| {
                                found.location == anchor.location && found.text == anchor.text
                            })
                        })
                        .or_else(|| {
                            self.find.view_rows.iter().position(|&index| {
                                self.find
                                    .results
                                    .get(index)
                                    .is_some_and(|found| found.location == anchor.location)
                            })
                        })
                {
                    self.find.current = Some(row);
                    let list = self.find.widgets.list;
                    ui[list].select(Some(row));
                }
            } else {
                let total = self.find.results.len();
                let groups: std::collections::HashSet<_> =
                    self.find.results.iter().map(SearchMatch::group).collect();
                if self.find.log_summary {
                    let summary = format!(
                        "Find: {total} result{} in {} group{} ({} ms)",
                        if total == 1 { "" } else { "s" },
                        groups.len(),
                        if groups.len() == 1 { "" } else { "s" },
                        self.find.last_ms
                    );
                    self.log_output(ui, summary);
                }
                if added || done {
                    self.find.refresh_results(ui, Some(&project));
                    crate::shell::badges::update_find(self, ui);
                }
            }
        } else {
            self.find.job = job;
        }
    }

    fn find_thumb_ready(&mut self, ui: &mut Ui<Msg>, ready: ThumbReady) {
        let key = ready.into_key();
        if !self.find.pending.remove(&key) {
            return;
        }
        let image = self
            .find
            .service
            .as_ref()
            .and_then(|service| service.get(&key));
        let Some(image) = image else {
            return;
        };
        self.find.add_thumbnail(key, image);
        if let Some(project) = self.open.as_ref().map(|open| open.project.clone()) {
            self.find.refresh_results(ui, Some(&project));
            crate::shell::badges::update_find(self, ui);
        }
    }

    fn activate_find_row(&mut self, ui: &mut Ui<Msg>, item_row: usize) {
        self.activate_find_row_mode(ui, item_row, false);
    }

    fn activate_find_row_mode(&mut self, ui: &mut Ui<Msg>, item_row: usize, preview: bool) {
        let Some(result_index) = self.find.view_rows.get(item_row).copied() else {
            return;
        };
        let Some(search_match) = self.find.results.get(result_index).cloned() else {
            return;
        };
        self.find.current = Some(item_row);
        let list = self.find.widgets.list;
        ui[list].select(Some(item_row));
        self.activate_search_match(ui, &search_match, preview);
    }

    fn activate_search_match(
        &mut self,
        ui: &mut Ui<Msg>,
        search_match: &SearchMatch,
        preview: bool,
    ) {
        match &search_match.location {
            SearchLocation::Record { table, key, path } => {
                let doc = DocKey::Record {
                    table: table.clone(),
                    key: key.clone(),
                };
                if preview {
                    self.open_document_preview(doc.clone(), ui);
                } else {
                    self.open_document(doc.clone(), ui);
                }
                if let Some(path) = path {
                    self.focus_find_field(ui, &doc, path);
                }
            }
            SearchLocation::Attached {
                owner_table,
                owner_key,
                table,
                index,
                path,
            } => {
                let doc = DocKey::Record {
                    table: owner_table.clone(),
                    key: owner_key.clone(),
                };
                if preview {
                    self.open_document_preview(doc.clone(), ui);
                } else {
                    self.open_document(doc.clone(), ui);
                }
                let full = if let Some(path) = path {
                    if path.as_str().is_empty() {
                        format!("{table}[{index}]")
                    } else {
                        format!("{table}[{index}].{}", path.as_str())
                    }
                } else {
                    format!("{table}[{index}]")
                };
                self.focus_find_field(ui, &doc, &FieldPath::new(full));
            }
            SearchLocation::Map { key, x, y, .. } => {
                let tile = match (x, y) {
                    (Some(x), Some(y)) => Some((*x, *y)),
                    _ => None,
                };
                let key = key.clone();
                if preview {
                    self.open_map_at_preview(ui, &key, tile);
                } else {
                    self.open_map_at(ui, &key, tile);
                }
            }
            SearchLocation::ClientText { file, line } | SearchLocation::HelpPage { file, line } => {
                self.open_text_at_mode(ui, file, *line, preview);
            }
            SearchLocation::Quest { key, line } => {
                let key = key.clone();
                if preview {
                    self.open_quest_at_preview(ui, &key, Some(*line), None);
                } else {
                    self.open_quest_at(ui, &key, Some(*line), None);
                }
            }
        }
    }

    fn focus_find_field(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, path: &FieldPath) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == doc)
        else {
            return;
        };
        let Some(editor) = self.documents[index].editor.as_mut() else {
            return;
        };
        if record_editor::focus_field(ui, editor, &project, path) {
            if let DocKey::Record { table, .. } = doc {
                self.remembered_tabs
                    .insert(table.clone(), editor.active_tab_caption());
            }
            match editor.fields.get(path) {
                Some(crate::editor::record::FieldBinding::Str { widget }) => {
                    ui[*widget].select_all();
                }
                Some(crate::editor::record::FieldBinding::IntEdit { widget }) => {
                    ui[*widget].select_all();
                }
                _ => {}
            }
        }
    }

    pub(crate) fn open_text_at(&mut self, ui: &mut Ui<Msg>, file: &str, line: u32) {
        self.open_text_at_mode(ui, file, line, false);
    }

    pub(crate) fn open_text_at_preview(&mut self, ui: &mut Ui<Msg>, file: &str, line: u32) {
        self.open_text_at_mode(ui, file, line, true);
    }

    pub(crate) fn open_text_at_mode(
        &mut self,
        ui: &mut Ui<Msg>,
        file: &str,
        line: u32,
        preview: bool,
    ) {
        let original = file.to_owned();
        let file = self
            .open
            .as_ref()
            .and_then(|open| crate::strings_doc::canonical_string_document(&open.project, file))
            .unwrap_or_else(|| file.to_owned());
        let doc = DocKey::Text(file);
        let index = if let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key == doc)
        {
            if !preview {
                self.promote_preview_index(ui, index);
            }
            ui.activate_panel(self.documents[index].panel);
            index
        } else {
            if preview {
                self.open_document_preview(doc.clone(), ui);
            } else {
                self.open_document(doc.clone(), ui);
            }
            let Some(index) = self
                .documents
                .iter()
                .position(|document| document.key == doc)
            else {
                return;
            };
            index
        };
        if self.documents[index].strings.is_some() {
            let column = self
                .open
                .as_ref()
                .and_then(|open| {
                    let stem = original.strip_prefix("strings/")?.strip_suffix(".toml")?;
                    let group = open.project.string_schema.group_for_file(stem)?.0;
                    group
                        .columns
                        .iter()
                        .position(|candidate| candidate.file == stem)
                        .map(|index| index + 1)
                })
                .unwrap_or(1);
            if column == 1 {
                crate::strings_doc::focus_strings_line(self, ui, &doc, line);
            } else {
                crate::strings_doc::focus_strings_cell(self, ui, &doc, line, column);
            }
            return;
        }
        let Some(memo) = self.documents[index].text else {
            return;
        };
        let text = ui[memo].text().to_owned();
        let (start, end) = line_char_range(&text, line);
        ui[memo].set_caret(start);
        ui[memo].select(start, end);
        ui.focus(memo);
    }

    /// Opens a client data document (EDF table or EHF help page) as an
    /// editable tab.
    pub(crate) fn open_text_document(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        crate::help_doc::open_text_document(self, ui, key);
    }
}
