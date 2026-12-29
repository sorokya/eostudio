//! Seeded random UI exercise (robustness review) and focused robustness checks.
//!
//! The random exercise drives user-level messages and pointer/keyboard input through the
//! headless harness on both a real imported project and an empty new project. After every
//! step it checks UI containment, dirty markers and undo stacks; periodically it saves the
//! project and verifies that reloading from disk gives the same project data.

use super::harness::*;

use eostudio_core::project::blank_record;

use bevel::{Button, ModalResult};

use crate::dialogs::messages::WorkMsg;
use crate::map_doc::LayerToggle;
use crate::map_edit::{
    MapEditMsg,
    layers::{LayerEntry, LayerId, LayerKind},
    tools::Tool,
};
use crate::msg::{DockMsg, GfxMsg, HelpDocMsg, ProjectMsg, QuestMsg, StringsMsg, WatchMsg};

const RESIZE_SIZES: &[(i32, i32)] = &[
    (640, 480),
    (800, 600),
    (1024, 768),
    (1100, 720),
    (1366, 768),
    (1920, 1080),
    (2560, 1440),
];

// ---------------------------------------------------------------------------
// Deterministic RNG (no external dependency)
// ---------------------------------------------------------------------------

struct RobustRng {
    state: u64,
}

impl RobustRng {
    fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xd1b5_4a32_d192_ed03,
        }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in.max(1)) == 0
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            items.get(self.below(items.len()))
        }
    }

    fn i64_range(&mut self, lo: i64, hi: i64) -> i64 {
        if lo >= hi {
            lo
        } else {
            let span = (hi as i128 - lo as i128 + 1) as u128;
            let value = (u128::from(self.next()) % span) as i128 + i128::from(lo);
            value as i64
        }
    }
}

fn random_text(rng: &mut RobustRng) -> String {
    match rng.below(10) {
        0 => String::new(),
        1 => " ".repeat(rng.below(12)),
        2 => [
            "héllo wörld",
            "世界",
            "Ελληνικά",
            "🚀🦀",
            "a\u{200b}b",
            "ÅÄÖåäö",
        ]
        .get(rng.below(6))
        .copied()
        .unwrap_or("unicode")
        .to_owned(),
        3 => {
            let len = 600 + rng.below(2400);
            let ch = ['A', 'x', '9', ' ', 'é'][rng.below(5)];
            std::iter::repeat_n(ch, len).collect()
        }
        4 => [
            "\n",
            "\t\r",
            "\"quoted\"",
            "'single'",
            "\\back\\slash",
            "{}[]<>&;",
        ][rng.below(6)]
        .to_owned(),
        5 => [
            "-1",
            "0",
            "999999999999999999999999999999999999",
            "1.5e400",
            "--1",
            "0x10",
            "+42",
            "NaN",
        ]
        .get(rng.below(8))
        .copied()
        .unwrap_or("0")
        .to_owned(),
        6 => {
            let len = 1 + rng.below(20);
            let mut out = String::new();
            for _ in 0..len {
                let c = match rng.below(4) {
                    0 => 'a',
                    1 => 'Z',
                    2 => '0',
                    _ => ' ',
                };
                out.push(c);
            }
            out
        }
        7 => "Crow".to_owned(),
        8 => {
            "A very long, ordinary-looking display name with punctuation, numbers 12345 and spaces"
                .to_owned()
        }
        _ => format!("s{}", rng.next() % 100000),
    }
}

fn extreme_int(rng: &mut RobustRng) -> i64 {
    match rng.below(12) {
        0 => i64::MIN,
        1 => i64::MAX,
        2 => -1,
        3 => 0,
        4 => 1,
        5 => i64::from(i32::MAX) + 1,
        6 => i64::from(i32::MIN) - 1,
        7 => 255,
        8 => 256,
        9 => -255,
        _ => rng.i64_range(-1_000_000, 1_000_000),
    }
}

// ---------------------------------------------------------------------------
// Fixtures and targets
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum FixtureKind {
    Real,
    Empty,
}

struct Fixture {
    _temp: TempDir,
    _hooks: TestHooks,
    project_dir: PathBuf,
}

fn create_fixture(label: &str, kind: FixtureKind) -> Option<Fixture> {
    if matches!(kind, FixtureKind::Real) {
        let server = eostudio_testdata::server()?;
        let client_dir = eostudio_testdata::client()?;
        let temp = TempDir::new(label);
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("create test config directory");
        import_test_project_with_client(&server, &client_dir, &project_dir);
        let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        keep_new_projects_in(&temp);
        Some(Fixture {
            _temp: temp,
            _hooks: hooks,
            project_dir,
        })
    } else {
        let temp = TempDir::new(label);
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("create test config directory");
        let mut project = Project::from_preset("0.3.x", "Empty Robust Project")
            .expect("create empty preset project");
        let root = project_dir.to_string_lossy().into_owned();
        project.save(&NativeFs, &root).expect("save empty project");
        let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        keep_new_projects_in(&temp);
        Some(Fixture {
            _temp: temp,
            _hooks: hooks,
            project_dir,
        })
    }
}

/// Random New Project / Import actions must create projects inside the fixture's
/// temp dir, never in the process's current directory (the crate folder).
fn keep_new_projects_in(temp: &TempDir) {
    let projects = temp.path.join("projects");
    fs::create_dir_all(&projects).expect("create test projects directory");
    let settings = crate::settings::Settings {
        default_projects_folder: projects.to_string_lossy().into_owned(),
        ..crate::settings::Settings::default()
    };
    settings.save().expect("save test settings");
}

fn wait_for_project_open(h: &mut Harness<App>, path: &Path, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while !(h.app().open.as_ref().is_some_and(|open| open.path == path)
        && h.app().pending_load.is_none())
    {
        assert!(
            Instant::now() < deadline,
            "project {} did not open in time (pending_load={:?})",
            path.display(),
            h.app().pending_load
        );
        let _ = h.wait_for_message(Duration::from_millis(25));
        let _ = h.render();
    }
    let _ = h.render();
}

#[derive(Clone, Debug)]
struct TreeTarget {
    section: String,
    node_key: String,
    doc: DocKey,
}

fn tree_targets(project: &Project) -> Vec<TreeTarget> {
    let mut out = Vec::new();
    for table in [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "inns",
        "skill_masters",
    ] {
        if let Some(records) = project.tables.get(table) {
            for key in records.keys() {
                out.push(TreeTarget {
                    section: table.to_owned(),
                    node_key: format!("record:{table}:{}", key.as_str()),
                    doc: DocKey::Record {
                        table: table.to_owned(),
                        key: key.clone(),
                    },
                });
            }
        }
    }
    for key in project.map_documents.keys() {
        out.push(TreeTarget {
            section: "maps".to_owned(),
            node_key: format!("map:{}", key.as_str()),
            doc: DocKey::Map(key.clone()),
        });
    }
    for key in project.quests.keys() {
        out.push(TreeTarget {
            section: "quests".to_owned(),
            node_key: format!("quest:{}", key.as_str()),
            doc: DocKey::Quest(key.clone()),
        });
    }
    for file in project.graphics.files.keys() {
        out.push(TreeTarget {
            section: "graphics".to_owned(),
            node_key: format!("gfx:{file}"),
            doc: DocKey::Gfx(file.clone()),
        });
    }
    for relative in project.client_files.keys() {
        if relative.starts_with("strings/") && relative.ends_with(".toml") {
            out.push(TreeTarget {
                section: "strings".to_owned(),
                node_key: format!("string:{relative}"),
                doc: DocKey::Text(relative.clone()),
            });
        } else if relative.starts_with("help/") && relative.ends_with(".txt") {
            out.push(TreeTarget {
                section: "help".to_owned(),
                node_key: format!("help:{relative}"),
                doc: DocKey::Text(relative.clone()),
            });
        }
    }
    out
}

struct RobustCtx {
    project_dir: PathBuf,
    targets: Vec<TreeTarget>,
}

impl RobustCtx {
    fn new(project_dir: PathBuf, project: &Project) -> Self {
        Self {
            project_dir,
            targets: tree_targets(project),
        }
    }
}

fn open_target_from_tree(h: &mut Harness<App>, target: &TreeTarget) {
    let tree = h.app().project_tree;
    if h.ui()[tree].find(&target.node_key).is_none() {
        let root_key = format!("table:{}", target.section);
        if let Some(root) = h.ui()[tree].find(&root_key) {
            h.send(Msg::Tree(TreeMsg::Expand(root)));
        }
    }
    let tree = h.app().project_tree;
    let Some(node) = h.ui()[tree].find(&target.node_key) else {
        return;
    };
    h.ui()[tree].select(Some(node));
    h.send(Msg::Tree(TreeMsg::Activate(node)));
}

fn open_direct(h: &mut Harness<App>, doc: &DocKey) {
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
}

fn open_record_target(
    h: &mut Harness<App>,
    rng: &mut RobustRng,
    ctx: &RobustCtx,
) -> Option<DocKey> {
    let candidates: Vec<&TreeTarget> = ctx
        .targets
        .iter()
        .filter(|target| matches!(target.doc, DocKey::Record { .. }))
        .collect();
    let target = (*rng.pick(&candidates)?).clone();
    open_direct(h, &target.doc);
    Some(target.doc)
}

fn open_of_kind(
    h: &mut Harness<App>,
    rng: &mut RobustRng,
    ctx: &RobustCtx,
    kind: u8,
) -> Option<DocKey> {
    let matches_kind = |doc: &DocKey| match kind {
        0 => matches!(doc, DocKey::Record { .. }),
        1 => matches!(doc, DocKey::Map(_)),
        2 => matches!(doc, DocKey::Quest(_)),
        3 => matches!(doc, DocKey::Gfx(_)),
        4 => match doc {
            DocKey::Text(file) => file.starts_with("strings/"),
            _ => false,
        },
        _ => match doc {
            DocKey::Text(file) => file.starts_with("help/"),
            _ => false,
        },
    };
    if let Some(doc) = h
        .app()
        .documents
        .iter()
        .filter(|document| document.open && matches_kind(&document.key))
        .map(|document| document.key.clone())
        .collect::<Vec<_>>()
        .get(
            rng.below(
                h.app()
                    .documents
                    .iter()
                    .filter(|document| document.open && matches_kind(&document.key))
                    .count()
                    .max(1),
            ),
        )
        .cloned()
    {
        return Some(doc);
    }
    let candidates: Vec<&TreeTarget> = ctx
        .targets
        .iter()
        .filter(|target| matches_kind(&target.doc))
        .collect();
    let target = (*rng.pick(&candidates)?).clone();
    open_direct(h, &target.doc);
    Some(target.doc)
}

fn doc_of_kind(h: &Harness<App>, kind: u8) -> Vec<DocKey> {
    h.app()
        .documents
        .iter()
        .filter(|document| document.open)
        .filter(|document| match kind {
            0 => document.editor.is_some(),
            1 => document.map.is_some(),
            2 => document.quest.is_some(),
            3 => document.gfx.is_some(),
            4 => document.strings.is_some(),
            _ => document.help.is_some(),
        })
        .map(|document| document.key.clone())
        .collect()
}

// ---------------------------------------------------------------------------
// Dialog/picker detection
// ---------------------------------------------------------------------------

fn dialog_is_open(h: &Harness<App>) -> bool {
    let app = h.app();
    app.open_dialog
        || app.open_dialog_form.is_some()
        || app.new_project_dialog.is_some()
        || app.import_dialog.is_some()
        || app.export_dialog.is_some()
        || app.build_dialog.is_some()
        || app.targets_dialog.is_some()
        || app.settings_dialog.is_some()
        || app.schema_update_dialog.is_some()
        || app.delete_dialog.is_some()
        || app.rename_key_dialog.is_some()
        || app.new_map_dialog.is_some()
        || app.new_quest_dialog.is_some()
        || app.new_help_dialog.is_some()
        || app.quest_translate_dialog.is_some()
        || app.gfx_picker.is_some()
        || app.gfx_dialog.is_some()
        || app.coord_picker.is_some()
        || h.find::<Button<Msg>>("Yes").is_some()
        || h.find::<Button<Msg>>("No").is_some()
        || h.find::<Button<Msg>>("Save").is_some()
        || h.find::<Button<Msg>>("OK").is_some()
}

fn ref_picker_open(h: &mut Harness<App>) -> bool {
    let pick = h.app().ref_ui.picker.pick_list();
    h.ui()[pick].is_open()
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Action {
    OpenFromTree,
    SwitchTab(u8),
    CloseTab,
    OpenDirect,
    EditField,
    RefPicker,
    UndoRedo { undo: bool, count: usize },
    MapStroke,
    MapClipboard,
    MapControls,
    ClickEditorButton,
    TogglePanel(u8),
    DockOp(u8),
    Save,
    CloseReopen,
    Resize(i32, i32),
    DialogKey(u8),
    StringsEdit(u8),
    HelpEdit,
    QuestEdit(u8),
    GfxDocOp(u8),
    Keyboard(u8),
}

fn choose_action(h: &mut Harness<App>, rng: &mut RobustRng) -> Action {
    if ref_picker_open(h) {
        return Action::RefPicker;
    }
    if dialog_is_open(h) {
        return Action::DialogKey(rng.below(4) as u8);
    }
    let open_docs = h
        .app()
        .documents
        .iter()
        .filter(|document| document.open)
        .count();
    if open_docs >= 12 {
        return match rng.below(6) {
            0..=3 => Action::CloseTab,
            4 => Action::SwitchTab(rng.below(4) as u8),
            _ => Action::UndoRedo {
                undo: rng.below(2) == 0,
                count: 1 + rng.below(4),
            },
        };
    }
    if h.app().open.is_none() {
        return match rng.below(12) {
            0..=5 => Action::CloseReopen,
            6..=7 => Action::Resize(
                *rng.pick(RESIZE_SIZES).map(|size| &size.0).unwrap_or(&1024),
                *rng.pick(RESIZE_SIZES).map(|size| &size.1).unwrap_or(&768),
            ),
            8..=9 => Action::TogglePanel(rng.below(4) as u8),
            10 => Action::DockOp(rng.below(3) as u8),
            _ => Action::Keyboard(rng.below(8) as u8),
        };
    }
    let pick = rng.below(100);
    match pick {
        0..=10 => Action::OpenFromTree,
        11..=17 => Action::SwitchTab(rng.below(4) as u8),
        18..=21 => Action::CloseTab,
        22..=26 => Action::OpenDirect,
        27..=38 => Action::EditField,
        39..=42 => Action::RefPicker,
        43..=48 => Action::UndoRedo {
            undo: rng.below(2) == 0,
            count: 1 + rng.below(6),
        },
        49..=58 => Action::MapStroke,
        59..=63 => Action::MapClipboard,
        64..=68 => Action::MapControls,
        69..=74 => Action::ClickEditorButton,
        75..=78 => Action::TogglePanel(rng.below(4) as u8),
        79..=82 => Action::DockOp(rng.below(3) as u8),
        83..=86 => Action::Save,
        87..=88 => Action::CloseReopen,
        89..=91 => {
            let (w, hh) = *rng.pick(RESIZE_SIZES).unwrap_or(&(1024, 768));
            Action::Resize(w, hh)
        }
        92..=93 => Action::StringsEdit(rng.below(7) as u8),
        94 => Action::HelpEdit,
        95..=96 => Action::QuestEdit(rng.below(5) as u8),
        97 => Action::GfxDocOp(rng.below(8) as u8),
        98..=99 => Action::Keyboard(rng.below(8) as u8),
        _ => Action::Save,
    }
}

fn perform_action(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx, action: &Action) {
    match action {
        Action::OpenFromTree => {
            if ctx.targets.is_empty() {
                return;
            }
            let target = (*rng.pick(&ctx.targets).unwrap()).clone();
            open_target_from_tree(h, &target);
        }
        Action::SwitchTab(mode) => match mode {
            0 => {
                let open: Vec<DocKey> = h
                    .app()
                    .documents
                    .iter()
                    .filter(|document| document.open)
                    .map(|document| document.key.clone())
                    .collect();
                if let Some(doc) = rng.pick(&open) {
                    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
                }
            }
            1 => h.press_key(
                InputKey::Tab,
                Modifiers {
                    shift: rng.below(2) == 0,
                    ..Modifiers::CTRL
                },
            ),
            2 => h.send(Msg::Menu(MenuMsg::NextDocument)),
            _ => h.send(Msg::Menu(MenuMsg::PreviousDocument)),
        },
        Action::CloseTab => {
            let open: Vec<DocKey> = h
                .app()
                .documents
                .iter()
                .filter(|document| document.open)
                .map(|document| document.key.clone())
                .collect();
            if open.is_empty() {
                return;
            }
            let dock = h.app().dock;
            let active_id = h.ui()[dock].active_document_id().map(str::to_owned);
            let doc = if rng.chance(2) {
                active_id
                    .as_deref()
                    .and_then(|id| open.iter().find(|doc| doc.panel_id() == id).cloned())
                    .unwrap_or_else(|| open[0].clone())
            } else {
                rng.pick(&open).cloned().unwrap_or_else(|| open[0].clone())
            };
            if rng.chance(3) {
                h.send(Msg::Menu(MenuMsg::CloseDocument));
                let dock = h.app().dock;
                if let Some(active) = h.ui()[dock].active_document_id().map(str::to_owned)
                    && open.iter().any(|d| d.panel_id() == active)
                {
                    h.send(Msg::Dock(DockMsg::CloseRequested(active)));
                }
            } else {
                h.send(Msg::Dock(DockMsg::CloseRequested(doc.panel_id())));
            }
        }
        Action::OpenDirect => {
            if ctx.targets.is_empty() {
                return;
            }
            let target = (*rng.pick(&ctx.targets).unwrap()).clone();
            open_direct(h, &target.doc);
        }
        Action::EditField => perform_edit_field(h, rng, ctx),
        Action::RefPicker => perform_ref_picker(h, rng, ctx),
        Action::UndoRedo { undo, count } => {
            for _ in 0..*count {
                h.send(Msg::Menu(MenuMsg::Undo));
                if !*undo {
                    // Interleave a little: a burst of undo steps still exercises redo on
                    // some reverted history.
                }
            }
            if !*undo {
                for _ in 0..*count {
                    h.send(Msg::Menu(MenuMsg::Redo));
                }
            }
        }
        Action::MapStroke => perform_map_stroke(h, rng, ctx),
        Action::MapClipboard => perform_map_clipboard(h, rng, ctx),
        Action::MapControls => perform_map_controls(h, rng, ctx),
        Action::ClickEditorButton => perform_click_editor_button(h, rng),
        Action::TogglePanel(kind) => match kind {
            0 => h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Project))),
            1 => h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems))),
            2 => h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Output))),
            _ => h.send(Msg::View(ViewMsg::ResetLayout)),
        },
        Action::DockOp(kind) => {
            let ids = [
                crate::shell::dock::PROJECT_ID,
                crate::shell::dock::PROBLEMS_ID,
                crate::shell::dock::OUTPUT_ID,
                crate::shell::dock::FIND_ID,
                crate::shell::dock::GIT_ID,
                crate::map_edit::palette::PALETTE_PANEL_ID,
                crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID,
                crate::map_edit::properties::PROPERTIES_PANEL_ID,
            ];
            let id = (*rng.pick(&ids).unwrap()).to_owned();
            match kind {
                0 => h.send(Msg::Dock(DockMsg::Activate(id))),
                1 => h.send(Msg::Dock(DockMsg::CloseRequested(id))),
                _ => h.send(Msg::Dock(DockMsg::LayoutChanged)),
            }
        }
        Action::Save => h.send(Msg::Menu(MenuMsg::Save)),
        Action::CloseReopen => perform_close_reopen(h, ctx),
        Action::Resize(width, height) => {
            let form = h.app().form;
            h.ui().set_form_size(form, *width, *height);
            let _ = h.render();
        }
        Action::DialogKey(choice) => perform_dialog_key(h, rng, *choice),
        Action::StringsEdit(op) => perform_strings_edit(h, rng, ctx, *op),
        Action::HelpEdit => perform_help_edit(h, rng, ctx),
        Action::QuestEdit(op) => perform_quest_edit(h, rng, ctx, *op),
        Action::GfxDocOp(op) => perform_gfx_action(h, rng, ctx, *op),
        Action::Keyboard(key) => match key {
            0 => h.press_key(InputKey::Escape, Modifiers::NONE),
            1 => h.press_key(InputKey::Enter, Modifiers::NONE),
            2 => h.press_key(InputKey::Tab, Modifiers::NONE),
            3 => h.press_key(InputKey::Up, Modifiers::NONE),
            4 => h.press_key(InputKey::Down, Modifiers::NONE),
            5 => h.press_key(InputKey::Left, Modifiers::NONE),
            6 => h.press_key(InputKey::Right, Modifiers::NONE),
            _ => h.press_key(InputKey::Home, Modifiers::NONE),
        },
    }
}

fn perform_dialog_key(h: &mut Harness<App>, rng: &mut RobustRng, choice: u8) {
    if ref_picker_open(h) {
        perform_ref_picker(
            h,
            rng,
            &RobustCtx {
                project_dir: PathBuf::new(),
                targets: Vec::new(),
            },
        );
        return;
    }
    match choice {
        0 => h.press_key(InputKey::Escape, Modifiers::NONE),
        1 => h.press_key(InputKey::Enter, Modifiers::NONE),
        2 => {
            let buttons: Vec<Handle<Button<Msg>>> = h
                .widgets::<Button<Msg>>()
                .into_iter()
                .filter(|button| h.widget_rect(*button).is_some())
                .collect();
            if let Some(button) = rng.pick(&buttons).copied() {
                h.click_widget(button);
            } else {
                h.press_key(InputKey::Escape, Modifiers::NONE);
            }
        }
        _ => {
            let edits: Vec<_> = h
                .widgets::<bevel::Edit<Msg>>()
                .into_iter()
                .filter(|edit| h.has_focus(*edit))
                .collect();
            if edits.is_empty() {
                h.press_key(InputKey::Escape, Modifiers::NONE);
            } else {
                h.type_text(&random_text(rng).chars().take(40).collect::<String>());
            }
        }
    }
}

fn perform_edit_field(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx) {
    #[derive(Clone)]
    enum Kind {
        IntSpin,
        IntEdit,
        Str,
        Bool,
        Enum { table: String, name: String },
        Choice { labels: usize },
        Ref,
    }
    let docs = doc_of_kind(h, 0);
    let doc = if docs.is_empty() {
        match open_record_target(h, rng, ctx) {
            Some(doc) => doc,
            None => return,
        }
    } else if rng.chance(3) {
        let target = open_record_target(h, rng, ctx);
        target.unwrap_or_else(|| rng.pick(&docs).cloned().unwrap())
    } else {
        rng.pick(&docs).cloned().unwrap()
    };
    let Some(index) = h.app().documents.iter().position(|d| d.key == doc) else {
        return;
    };
    if h.app().documents[index].editor.is_none() {
        return;
    }
    let fields: Vec<(FieldPath, Kind)> = {
        let editor = h.app().documents[index].editor.as_ref().unwrap();
        editor
            .fields
            .iter()
            .map(|(path, binding)| {
                let kind = match binding {
                    FieldBinding::IntSpin { .. } => Kind::IntSpin,
                    FieldBinding::IntEdit { .. } => Kind::IntEdit,
                    FieldBinding::Str { .. } => Kind::Str,
                    FieldBinding::Bool { .. } | FieldBinding::Checkbox { .. } => Kind::Bool,
                    FieldBinding::Enum {
                        schema_table,
                        enum_name,
                        ..
                    } => Kind::Enum {
                        table: schema_table.clone(),
                        name: enum_name.clone(),
                    },
                    FieldBinding::Choice { labels, .. } => Kind::Choice {
                        labels: labels.len(),
                    },
                    FieldBinding::Ref { .. } => Kind::Ref,
                };
                (path.clone(), kind)
            })
            .collect()
    };
    let Some((path, kind)) = rng.pick(&fields).cloned() else {
        return;
    };
    match kind {
        Kind::Str => {
            let value = random_text(rng);
            h.send(Msg::Editor(EditorMsg::Str {
                doc,
                path,
                value,
                coalesce: rng.chance(2),
            }));
        }
        Kind::IntSpin | Kind::IntEdit => {
            if rng.chance(2) {
                let value = extreme_int(rng);
                h.send(Msg::Editor(EditorMsg::Int { doc, path, value }));
            } else {
                let text = match rng.below(6) {
                    0 => String::new(),
                    1 => format!("{}", extreme_int(rng)),
                    2 => random_text(rng),
                    _ => format!("{}", rng.i64_range(-1_000_000, 1_000_000)),
                };
                h.send(Msg::Editor(EditorMsg::IntText { doc, path, text }));
            }
        }
        Kind::Bool => {
            h.send(Msg::Editor(EditorMsg::Bool {
                doc,
                path,
                value: rng.chance(2),
            }));
        }
        Kind::Enum { table, name } => {
            let count = h
                .app()
                .open
                .as_ref()
                .and_then(|open| open.project.schema(&table))
                .and_then(|schema| schema.enum_def(&name))
                .map(|def| def.values.len())
                .unwrap_or(1);
            let row = match rng.below(8) {
                0 => usize::MAX,
                1 => count.saturating_add(5),
                _ => rng.below(count.max(1)),
            };
            h.send(Msg::Editor(EditorMsg::Enum { doc, path, row }));
        }
        Kind::Choice { labels } => {
            let row = match rng.below(6) {
                0 => usize::MAX,
                1 => labels.saturating_add(3),
                _ => rng.below(labels.max(1)),
            };
            h.send(Msg::Editor(EditorMsg::Enum { doc, path, row }));
        }
        Kind::Ref => {
            if rng.chance(3) {
                h.send(Msg::Ref(RefMsg::Clear { doc, path }));
            } else {
                let filter = if rng.chance(4) {
                    Some(random_text(rng))
                } else {
                    None
                };
                h.send(Msg::Ref(RefMsg::OpenPicker { doc, path, filter }));
            }
        }
    }
}

fn perform_ref_picker(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx) {
    if ref_picker_open(h) {
        let len = h
            .app()
            .ref_ui
            .picker
            .entries()
            .map_or(0, |entries| entries.len());
        if len == 0 || rng.chance(4) {
            h.send(Msg::Ref(RefMsg::Cancelled));
        } else {
            let index = rng.below(len);
            h.send(Msg::Ref(RefMsg::Picked(index)));
        }
        return;
    }
    // Find a ref field on any open record editor or map stamp.
    let mut candidates = Vec::new();
    for document in &h.app().documents {
        if !document.open {
            continue;
        }
        if let Some(editor) = &document.editor {
            for (path, binding) in &editor.fields {
                if matches!(binding, FieldBinding::Ref { .. }) {
                    candidates.push((document.key.clone(), path.clone()));
                }
            }
        }
    }
    if candidates.is_empty() {
        let doc = match open_record_target(h, rng, ctx) {
            Some(doc) => doc,
            None => return,
        };
        let Some(index) = h.app().documents.iter().position(|d| d.key == doc) else {
            return;
        };
        if let Some(editor) = h.app().documents[index].editor.as_ref() {
            for (path, binding) in &editor.fields {
                if matches!(binding, FieldBinding::Ref { .. }) {
                    candidates.push((doc.clone(), path.clone()));
                }
            }
        }
    }
    let Some((doc, path)) = rng.pick(&candidates).cloned() else {
        return;
    };
    if rng.chance(5) {
        h.send(Msg::Ref(RefMsg::OpenPicker {
            doc,
            path,
            filter: Some(random_text(rng)),
        }));
        h.send(Msg::Ref(RefMsg::Cancelled));
    } else {
        h.send(Msg::Ref(RefMsg::OpenPicker {
            doc,
            path,
            filter: None,
        }));
    }
}

fn ensure_map_doc(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx) -> Option<DocKey> {
    let maps = doc_of_kind(h, 1);
    let doc = if maps.is_empty() {
        open_of_kind(h, rng, ctx, 1)?
    } else {
        rng.pick(&maps).cloned().unwrap()
    };
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    Some(doc)
}

fn map_bounds(h: &Harness<App>, doc: &DocKey) -> (i32, i32) {
    let DocKey::Map(key) = doc else {
        return (1, 1);
    };
    let Some(open) = h.app().open.as_ref() else {
        return (1, 1);
    };
    let Some(map) = open.project.map_documents.get(key) else {
        return (1, 1);
    };
    let Some(schema) = open.project.map_schema() else {
        return (1, 1);
    };
    (
        map_width(map, schema).max(1),
        map_height(map, schema).max(1),
    )
}

fn tile_point(h: &Harness<App>, doc: &DocKey, tile: (i32, i32)) -> Option<(Point, bevel::Rect)> {
    let map = m47_v1_map_doc(h, doc)?;
    let rect = h.widget_rect(map.viewport)?;
    let (sx, sy) = map.tile_screen_point(tile);
    let point = Point::new(rect.x + sx, rect.y + sy);
    if point.x >= rect.x && point.x < rect.right() && point.y >= rect.y && point.y < rect.bottom() {
        Some((point, rect))
    } else {
        None
    }
}

fn map_center_on(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
}

fn perform_map_stroke(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx) {
    let Some(doc) = ensure_map_doc(h, rng, ctx) else {
        return;
    };
    let entries: Vec<LayerEntry> = m47_v1_map_doc(h, &doc)
        .map(|map| map.layer_entries.clone())
        .unwrap_or_default();
    let Some(entry) = rng.pick(&entries).cloned() else {
        return;
    };
    let tools = [
        Tool::Brush,
        Tool::Eraser,
        Tool::Fill,
        Tool::EyeDropper,
        Tool::Brush,
    ];
    let tool = *rng.pick(&tools).unwrap_or(&Tool::Brush);
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetActiveLayer(entry.id.clone()),
    }));
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetTool(tool),
    }));
    match entry.kind {
        LayerKind::Graphic => {
            h.send(Msg::Map(MapMsg::Edit {
                doc: doc.clone(),
                edit: MapEditMsg::SelectGraphicTile {
                    layer: entry.id.key().to_owned(),
                    graphic: rng.below(10) as i32,
                },
            }));
        }
        LayerKind::Grid => {
            h.send(Msg::Map(MapMsg::Edit {
                doc: doc.clone(),
                edit: MapEditMsg::SelectGridValue {
                    layer: entry.id.key().to_owned(),
                    value: rng.below(4) as i32,
                },
            }));
        }
        LayerKind::Entity => {
            h.send(Msg::Map(MapMsg::Edit {
                doc: doc.clone(),
                edit: MapEditMsg::SelectStamp {
                    layer: entry.id.key().to_owned(),
                    index: 0,
                },
            }));
        }
    }
    if rng.chance(4) {
        let dx = rng.below(5) as i32 - 2;
        let dy = rng.below(5) as i32 - 2;
        h.send(Msg::Map(MapMsg::Edit {
            doc: doc.clone(),
            edit: MapEditMsg::ToggleShapeCell { dx, dy },
        }));
    }
    let (w, hh) = map_bounds(h, &doc);
    let a = (
        rng.below(w.max(1) as usize) as i32,
        rng.below(hh.max(1) as usize) as i32,
    );
    let b = (
        (a.0 + rng.below(3) as i32 - 1).clamp(0, w - 1),
        (a.1 + rng.below(3) as i32 - 1).clamp(0, hh - 1),
    );
    map_center_on(h, &doc, a);
    let _ = h.render();
    let Some((pa, _)) = tile_point(h, &doc, a) else {
        return;
    };
    if tool == Tool::Brush || tool == Tool::Eraser {
        if rng.chance(2) {
            if let Some((pb, _)) = tile_point(h, &doc, b) {
                h.pointer_move(pa);
                h.pointer_down();
                h.pointer_move(pb);
                h.pointer_up();
            }
        } else {
            h.click(pa);
        }
    } else {
        h.click(pa);
    }
}

fn perform_map_clipboard(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx) {
    let Some(doc) = ensure_map_doc(h, rng, ctx) else {
        return;
    };
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetTool(Tool::Select),
    }));
    let (w, hh) = map_bounds(h, &doc);
    let from = (
        rng.below(w.max(1) as usize) as i32,
        rng.below(hh.max(1) as usize) as i32,
    );
    let to = (
        (from.0 + rng.below(3) as i32).clamp(0, w - 1),
        (from.1 + rng.below(3) as i32).clamp(0, hh - 1),
    );
    let mid = ((from.0 + to.0) / 2, (from.1 + to.1) / 2);
    map_center_on(h, &doc, mid);
    let _ = h.render();
    if let (Some((p1, _)), Some((p2, _))) = (tile_point(h, &doc, from), tile_point(h, &doc, to)) {
        h.pointer_move(p1);
        h.mouse_button(MouseButton::Left, true);
        h.pointer_move(p2);
        h.mouse_button(MouseButton::Left, false);
    }
    for _ in 0..(1 + rng.below(4)) {
        match rng.below(7) {
            0 => h.send(Msg::Menu(MenuMsg::Copy)),
            1 => h.send(Msg::Menu(MenuMsg::Cut)),
            2 => h.send(Msg::Menu(MenuMsg::Paste)),
            3 => h.send(Msg::Menu(MenuMsg::Delete)),
            4 => h.send(Msg::Menu(MenuMsg::SelectNone)),
            5 => h.send(Msg::Map(MapMsg::Edit {
                doc: doc.clone(),
                edit: MapEditMsg::CancelPaste,
            })),
            _ => h.send(Msg::Map(MapMsg::Edit {
                doc: doc.clone(),
                edit: MapEditMsg::ClearSelection,
            })),
        }
    }
    if rng.chance(3) {
        let target = (
            rng.below(w.max(1) as usize) as i32,
            rng.below(hh.max(1) as usize) as i32,
        );
        map_center_on(h, &doc, target);
        let _ = h.render();
        if let Some((point, _)) = tile_point(h, &doc, target) {
            h.click(point);
        }
    }
}

fn perform_map_controls(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx) {
    let Some(doc) = ensure_map_doc(h, rng, ctx) else {
        return;
    };
    let entries: Vec<LayerEntry> = m47_v1_map_doc(h, &doc)
        .map(|map| map.layer_entries.clone())
        .unwrap_or_default();
    for _ in 0..(1 + rng.below(5)) {
        match rng.below(12) {
            0 => h.send(Msg::View(ViewMsg::MapZoomIn)),
            1 => h.send(Msg::View(ViewMsg::MapZoomOut)),
            2 => h.send(Msg::View(ViewMsg::MapZoomActual)),
            3 => h.send(Msg::View(ViewMsg::ToggleMapGrid)),
            4 => h.send(Msg::View(ViewMsg::ToggleMapSpecs)),
            5 => h.send(Msg::View(ViewMsg::ToggleMapAnimate)),
            6 => h.send(Msg::View(ViewMsg::ToggleMapOverlays)),
            7 => {
                if let Some(entry) = rng.pick(&entries) {
                    let layer = match &entry.id {
                        LayerId::Graphic(key) => LayerToggle::Graphic(key.clone()),
                        LayerId::Grid(key) | LayerId::Entity(key) => {
                            LayerToggle::Entity(key.clone())
                        }
                    };
                    h.send(Msg::Map(MapMsg::ToggleLayer {
                        doc: doc.clone(),
                        layer,
                        visible: rng.chance(2),
                    }));
                }
            }
            8 => {
                let filter = random_text(rng);
                h.send(Msg::Map(MapMsg::EntityFilter {
                    doc: doc.clone(),
                    text: filter,
                }));
            }
            9 => {
                let (w, hh) = map_bounds(h, &doc);
                let tile = (
                    rng.below(w.max(1) as usize) as i32,
                    rng.below(hh.max(1) as usize) as i32,
                );
                h.send(Msg::Map(MapMsg::CenterOn {
                    doc: doc.clone(),
                    tile: Some(tile),
                }));
            }
            10 => h.send(Msg::Map(MapMsg::ZoomIn { doc: doc.clone() })),
            _ => h.send(Msg::Map(MapMsg::ZoomOut { doc: doc.clone() })),
        }
    }
    // Occasionally use a main-toolbar map action too.
    match rng.below(4) {
        0 => h.send(Msg::View(ViewMsg::MapTool(
            *rng.pick(&Tool::ALL).unwrap_or(&Tool::Brush),
        ))),
        1 => h.send(Msg::View(ViewMsg::SetBrushShapePreset(rng.below(4) as i32))),
        2 => h.send(Msg::View(ViewMsg::MapBack)),
        _ => h.send(Msg::View(ViewMsg::MapForward)),
    }
}

fn perform_click_editor_button(h: &mut Harness<App>, rng: &mut RobustRng) {
    let dock = h.app().dock;
    let Some(active_id) = h.ui()[dock].active_document_id().map(str::to_owned) else {
        return;
    };
    let Some(document) = h
        .app()
        .documents
        .iter()
        .find(|document| document.open && document.key.panel_id() == active_id)
    else {
        return;
    };
    let panel = document.panel;
    let Some(panel_rect) = h.widget_rect(panel) else {
        return;
    };
    let buttons: Vec<Handle<Button<Msg>>> = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .filter(|button| {
            h.widget_rect(*button).is_some_and(|rect| {
                rect.x >= panel_rect.x
                    && rect.y >= panel_rect.y
                    && rect.right() <= panel_rect.right()
                    && rect.bottom() <= panel_rect.bottom()
            })
        })
        .collect();
    if let Some(button) = rng.pick(&buttons).copied() {
        h.click_widget(button);
    } else {
        let x = panel_rect.x + 8 + rng.below(panel_rect.width.max(16) as usize - 8) as i32;
        let y = panel_rect.y + 8 + rng.below(panel_rect.height.max(16) as usize - 8) as i32;
        h.click(Point::new(x, y));
    }
}

fn perform_close_reopen(h: &mut Harness<App>, ctx: &RobustCtx) {
    if h.app().pending_load.is_some() {
        return;
    }
    if h.app().open.is_some() {
        h.send(Msg::Menu(MenuMsg::CloseProject));
    } else {
        h.send(Msg::Menu(MenuMsg::OpenRecent(ctx.project_dir.clone())));
        wait_for_project_open(h, &ctx.project_dir, Duration::from_secs(30));
    }
}

fn perform_strings_edit(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx, op: u8) {
    let docs = doc_of_kind(h, 4);
    let doc = if docs.is_empty() {
        match open_of_kind(h, rng, ctx, 4) {
            Some(doc) => doc,
            None => return,
        }
    } else {
        rng.pick(&docs).cloned().unwrap()
    };
    let (visible_len, selected, lines_len) = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.strings.as_ref())
        .map(|s| (s.visible.len(), s.selected, s.edf.lines.len()))
        .unwrap_or((0, None, 0));
    match op {
        0 => h.send(Msg::Strings(StringsMsg::Filter {
            doc: doc.clone(),
            text: random_text(rng),
        })),
        1 | 2 => {
            let row = if rng.chance(5) {
                usize::MAX
            } else if visible_len == 0 {
                0
            } else {
                rng.below(visible_len)
            };
            h.send(Msg::Strings(StringsMsg::EditCell {
                doc,
                row,
                col: rng.below(2),
                text: random_text(rng),
            }));
        }
        3 => h.send(Msg::Strings(StringsMsg::AddLine { doc })),
        4 => h.send(Msg::Strings(StringsMsg::InsertLine { doc })),
        5 => {
            if selected.is_some() || rng.chance(2) {
                h.send(Msg::Strings(StringsMsg::RemoveLine { doc }));
            } else {
                h.send(Msg::Strings(StringsMsg::SelectLine {
                    doc,
                    row: rng.below(visible_len.max(1)),
                }));
            }
        }
        _ => {
            if selected.is_none() && lines_len > 0 {
                h.send(Msg::Strings(StringsMsg::SelectLine {
                    doc: doc.clone(),
                    row: rng.below(visible_len.max(1)),
                }));
            }
            h.send(Msg::Strings(StringsMsg::MoveLine {
                doc: doc.clone(),
                delta: rng.below(3) as i32 - 1,
            }));
        }
    }
}

fn perform_help_edit(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx) {
    let docs = doc_of_kind(h, 5);
    let doc = if docs.is_empty() {
        match open_of_kind(h, rng, ctx, 5) {
            Some(doc) => doc,
            None => return,
        }
    } else {
        rng.pick(&docs).cloned().unwrap()
    };
    let memo = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.help.as_ref())
        .map(|help| help.memo);
    let current = memo
        .map(|memo| h.ui()[memo].text().to_owned())
        .unwrap_or_default();
    if rng.chance(2) {
        let text = if rng.chance(3) {
            random_text(rng)
        } else {
            format!("{current}\n{}", random_text(rng))
        };
        h.send(Msg::HelpDoc(HelpDocMsg::TextChanged { doc, text }));
    } else {
        h.send(Msg::HelpDoc(HelpDocMsg::PreviewClick {
            doc,
            x: rng.below(500) as i32,
            y: rng.below(400) as i32,
        }));
    }
}

fn perform_quest_edit(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx, op: u8) {
    let docs = doc_of_kind(h, 2);
    let doc = if docs.is_empty() {
        match open_of_kind(h, rng, ctx, 2) {
            Some(doc) => doc,
            None => return,
        }
    } else {
        rng.pick(&docs).cloned().unwrap()
    };
    match op {
        0 => {
            // Quest sources are CP1252 text; use mostly ASCII plus representable accents.
            let text = match rng.below(6) {
                0 => String::new(),
                1 => "state Start\n{\n\taction End()\n}\n".to_owned(),
                2 => "this is not a quest\n".to_owned(),
                3 => "x".repeat(400),
                4 => "// comment\n".to_owned(),
                _ => "Main\n{\n\tquestname \"Café\"\n}\nstate Begin\n{\n\taction End()\n}\n"
                    .to_owned(),
            };
            h.send(Msg::Quest(QuestMsg::TextChanged { doc, text }));
        }
        1 => h.send(Msg::Quest(QuestMsg::MetaTitle {
            doc,
            text: random_text(rng),
        })),
        2 => h.send(Msg::Quest(QuestMsg::TabSelected {
            doc,
            index: rng.below(4),
        })),
        3 => h.send(Msg::Quest(QuestMsg::GraphResize {
            doc,
            width: 1 + rng.below(600) as i32,
            height: 1 + rng.below(400) as i32,
        })),
        _ => h.send(Msg::Quest(QuestMsg::TextChanged {
            doc,
            text: "state A { }".to_owned(),
        })),
    }
}

fn perform_gfx_action(h: &mut Harness<App>, rng: &mut RobustRng, ctx: &RobustCtx, op: u8) {
    let docs = doc_of_kind(h, 3);
    let doc = if docs.is_empty() {
        match open_of_kind(h, rng, ctx, 3) {
            Some(doc) => doc,
            None => return,
        }
    } else {
        rng.pick(&docs).cloned().unwrap()
    };
    let (entries_len, visible_len) = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.gfx.as_ref())
        .map(|gfx| (gfx.entries.len(), gfx.visible.len()))
        .unwrap_or((0, 0));
    match op {
        0 => h.send(Msg::Gfx(GfxMsg::DocFilter {
            doc,
            text: random_text(rng),
        })),
        1 | 2 => {
            let row = if rng.chance(5) {
                usize::MAX
            } else if visible_len == 0 {
                0
            } else {
                rng.below(visible_len + 2)
            };
            h.send(Msg::Gfx(GfxMsg::DocSelect { doc, row }));
        }
        3 => h.send(Msg::Gfx(GfxMsg::DocDirection {
            doc,
            direction: match rng.below(4) {
                0 => Direction::Up,
                1 => Direction::Down,
                2 => Direction::Left,
                _ => Direction::Right,
            },
        })),
        4 => h.send(Msg::Gfx(GfxMsg::DocAction {
            doc,
            row: rng.below(entries_len.max(1) + 2),
        })),
        5 => h.send(Msg::Gfx(GfxMsg::DocAnimate {
            doc,
            animate: rng.chance(2),
        })),
        6 => h.send(Msg::Gfx(GfxMsg::DocGender {
            doc,
            male: rng.chance(2),
        })),
        _ => h.send(Msg::Gfx(GfxMsg::DocPlay {
            doc,
            playing: rng.chance(2),
        })),
    }
}

// ---------------------------------------------------------------------------
// Invariants and periodic save → reload
// ---------------------------------------------------------------------------

fn assert_in_inner(name: &str, rect: bevel::Rect, parent: bevel::Rect) {
    assert!(
        rect.x >= parent.x - 1
            && rect.y >= parent.y - 1
            && rect.right() <= parent.right() + 1
            && rect.bottom() <= parent.bottom() + 1,
        "{name} {rect:?} leaves its parent {parent:?}"
    );
}

fn assert_invariants(h: &mut Harness<App>) {
    let _ = h.render();
    let form = h.app().form;
    let caption = h
        .ui()
        .form_caption(form)
        .expect("main form caption")
        .to_owned();
    let open_present = h.app().open.is_some();
    let project_dirty = h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.project.is_dirty());

    struct DocCheck {
        key: DocKey,
        dirty: bool,
        cursor: usize,
        len: usize,
        can_undo: bool,
        can_redo: bool,
        expect_dirty: Option<bool>,
        open: bool,
    }
    let checks: Vec<DocCheck> = h
        .app()
        .documents
        .iter()
        .map(|document| {
            let expect_dirty = if let Some(quest) = &document.quest {
                Some(quest.current != quest.saved || quest.dialect != quest.saved_dialect)
            } else if document.schema_doc.is_some()
                || document.gfx.is_some()
                || document.git.is_some()
                || document.loss.is_some()
            {
                None
            } else {
                Some(!document.undo.is_clean_at(document.save_point))
            };
            DocCheck {
                key: document.key.clone(),
                dirty: document.dirty,
                cursor: document.undo.cursor(),
                len: document.undo.len(),
                can_undo: document.undo.can_undo(),
                can_redo: document.undo.can_redo(),
                expect_dirty,
                open: document.open,
            }
        })
        .collect();
    let project_undo_sane = {
        let undo = &h.app().project_undo;
        undo.cursor() <= undo.len()
            && undo.can_undo() == (undo.cursor() > 0)
            && undo.can_redo() == (undo.cursor() < undo.len())
    };
    assert!(project_undo_sane, "project undo stack is out of sync");

    let any_doc_dirty = checks.iter().any(|doc| doc.dirty);
    if open_present {
        assert_eq!(
            caption.ends_with(" *"),
            project_dirty || any_doc_dirty,
            "window title dirty marker disagrees with unsaved state: caption={caption:?} project_dirty={project_dirty} docs_dirty={any_doc_dirty}"
        );
    } else {
        assert_eq!(caption, "EO Studio", "closed project title");
        assert!(checks.is_empty(), "documents remain open without a project");
    }

    let dock = h.app().dock;
    for doc in &checks {
        assert!(
            doc.cursor <= doc.len,
            "{:?}: undo cursor {} > len {}",
            doc.key,
            doc.cursor,
            doc.len
        );
        assert_eq!(
            doc.can_undo,
            doc.cursor > 0,
            "{:?}: can_undo disagrees with cursor",
            doc.key
        );
        assert_eq!(
            doc.can_redo,
            doc.cursor < doc.len,
            "{:?}: can_redo disagrees with cursor",
            doc.key
        );
        if let Some(expected) = doc.expect_dirty {
            assert_eq!(
                doc.dirty, expected,
                "{:?}: dirty marker {} disagrees with save point {}",
                doc.key, doc.dirty, expected
            );
        }
        if doc.open {
            let id = doc.key.panel_id();
            assert_eq!(
                h.ui()[dock].is_panel_dirty(&id),
                Some(doc.dirty),
                "{:?}: dock tab dirty marker disagrees with document dirty",
                doc.key
            );
        }
    }

    let client = h.form_client_rect(form).expect("main form client rect");
    let toolbar = h.app().toolbar;
    let status = h.app().status;
    for (name, rect) in [
        ("dock", h.widget_rect(dock)),
        ("toolbar", h.widget_rect(toolbar)),
        ("status", h.widget_rect(status)),
    ] {
        if let Some(rect) = rect {
            assert_in_inner(name, rect, client);
        }
    }
    let dock_rect = h.widget_rect(dock);
    if let Some(active_id) = h.ui()[dock].active_document_id().map(str::to_owned)
        && let Some(panel) = h
            .app()
            .documents
            .iter()
            .find(|document| document.open && document.key.panel_id() == active_id)
            .map(|document| document.panel)
        && let (Some(panel_rect), Some(host_rect)) = (h.widget_rect(panel), dock_rect)
    {
        assert_in_inner("active document panel", panel_rect, host_rect);
    }

    // Detailed parent/child containment of the active record editor at the current size.
    let active_index = h.ui()[dock]
        .active_document_id()
        .map(str::to_owned)
        .and_then(|id| {
            h.app()
                .documents
                .iter()
                .position(|document| document.open && document.key.panel_id() == id)
        });
    if let Some(index) = active_index {
        let doc_key = h
            .app()
            .documents
            .get(index)
            .map(|document| document.key.clone());
        let editor = h
            .app()
            .documents
            .get(index)
            .and_then(|document| document.editor.clone());
        if let Some(editor) = editor {
            let mut violations = editor.layout_violations(h.ui(), 4);
            if !violations.is_empty() {
                // A resize probe message changes widget bounds after the first layout pass;
                // settle one more frame before treating the layout as inconsistent.
                let _ = h.render();
                violations = editor.layout_violations(h.ui(), 4);
            }
            if !violations.is_empty() {
                let root = h.widget_rect(editor.root);
                let header = h.widget_rect(editor.header);
                let group = h.widget_rect(editor.record_group());
                let preview = editor.preview_host.and_then(|host| h.widget_rect(host));
                let scroll = h.widget_rect(editor.scroll);
                let active_tab = editor.active_tab_caption();
                panic!(
                    "active record editor {doc_key:?} (tab {active_tab}) layout violations: {violations:#?}; root={root:?} header={header:?} group={group:?} preview={preview:?} scroll={scroll:?}"
                );
            }
        }
    }
}

fn map_difference(
    left: &eostudio_core::map_model::MapDocument,
    right: &eostudio_core::map_model::MapDocument,
) -> String {
    if left.header != right.header {
        let mut keys: Vec<&String> = left.header.keys().chain(right.header.keys()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            if left.header.get(key) != right.header.get(key) {
                return format!(
                    "header.{key}: {:?} vs {:?}",
                    left.header.get(key),
                    right.header.get(key)
                );
            }
        }
    }
    if left.grid_layers != right.grid_layers {
        let mut keys: Vec<&String> = left
            .grid_layers
            .keys()
            .chain(right.grid_layers.keys())
            .collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let a = left.grid_layers.get(key);
            let b = right.grid_layers.get(key);
            if a != b {
                return match (a, b) {
                    (Some(a), Some(b)) => format!(
                        "grid_layer {key}: rows {} vs {}, row counts {:?} vs {:?}",
                        a.rows.len(),
                        b.rows.len(),
                        a.rows.iter().map(|r| r.tiles.len()).collect::<Vec<_>>(),
                        b.rows.iter().map(|r| r.tiles.len()).collect::<Vec<_>>()
                    ),
                    _ => format!("grid_layer {key}: {:?} vs {:?}", a.is_some(), b.is_some()),
                };
            }
        }
    }
    if left.graphic_layers != right.graphic_layers {
        let mut keys: Vec<&String> = left
            .graphic_layers
            .keys()
            .chain(right.graphic_layers.keys())
            .collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let a = left.graphic_layers.get(key);
            let b = right.graphic_layers.get(key);
            if a != b {
                return match (a, b) {
                    (Some(a), Some(b)) => format!(
                        "graphic_layer {key}: rows {} vs {}, row counts {:?} vs {:?}",
                        a.rows.len(),
                        b.rows.len(),
                        a.rows.iter().map(|r| r.tiles.len()).collect::<Vec<_>>(),
                        b.rows.iter().map(|r| r.tiles.len()).collect::<Vec<_>>()
                    ),
                    _ => format!(
                        "graphic_layer {key}: {:?} vs {:?}",
                        a.is_some(),
                        b.is_some()
                    ),
                };
            }
        }
    }
    if left.entity_layers != right.entity_layers {
        let mut keys: Vec<&String> = left
            .entity_layers
            .keys()
            .chain(right.entity_layers.keys())
            .collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let a = left.entity_layers.get(key);
            let b = right.entity_layers.get(key);
            if a != b {
                let (a, b) = (
                    a.cloned().unwrap_or_default(),
                    b.cloned().unwrap_or_default(),
                );
                for (index, (ra, rb)) in a.iter().zip(b.iter()).enumerate() {
                    if ra != rb {
                        let mut keys: Vec<&String> = ra.keys().chain(rb.keys()).collect();
                        keys.sort();
                        keys.dedup();
                        for field in keys {
                            if ra.get(field) != rb.get(field) {
                                return format!(
                                    "entity_layer {key}[{index}].{field}: {:?} vs {:?}",
                                    ra.get(field),
                                    rb.get(field)
                                );
                            }
                        }
                        return format!("entity_layer {key}[{index}] differs in key order");
                    }
                }
                return format!(
                    "entity_layer {key}: {} vs {} records (prefix equal)",
                    a.len(),
                    b.len()
                );
            }
        }
    }
    "unknown map difference".to_owned()
}

fn assert_keyed_equal<K: std::fmt::Debug + Eq + std::hash::Hash + Clone, V: PartialEq>(
    label: &str,
    before: &indexmap::IndexMap<K, V>,
    after: &indexmap::IndexMap<K, V>,
) {
    assert_eq!(before.len(), after.len(), "{label}: key count");
    for (key, value) in before {
        let Some(other) = after.get(key) else {
            panic!("{label}: {key:?} missing after reload");
        };
        assert!(value == other, "{label}: value differs for {key:?}");
    }
}

fn project_data_equal(before: &Project, after: &Project, context: &str) {
    assert!(before.manifest == after.manifest, "{context}: manifest");
    assert_keyed_equal(
        &format!("{context}: schemas"),
        &before.schemas,
        &after.schemas,
    );
    assert_eq!(before.tables.len(), after.tables.len(), "{context}: tables");
    for (table, records) in &before.tables {
        let Some(other) = after.tables.get(table) else {
            panic!("{context}: table {table} missing after reload");
        };
        assert_eq!(
            records.len(),
            other.len(),
            "{context}: {table} record count"
        );
        for (key, record) in records {
            let Some(other_record) = other.get(key) else {
                panic!("{context}: {table}/{key} missing after reload");
            };
            if record != other_record {
                let mut keys: Vec<&String> = record.keys().chain(other_record.keys()).collect();
                keys.sort();
                keys.dedup();
                for field in keys {
                    if record.get(field) != other_record.get(field) {
                        panic!(
                            "{context}: {table}/{key}.{field}: {:?} vs {:?}",
                            record.get(field),
                            other_record.get(field)
                        );
                    }
                }
            }
        }
    }
    assert_eq!(
        before.attached.len(),
        after.attached.len(),
        "{context}: attached tables"
    );
    for (table, owners) in &before.attached {
        let Some(other_owners) = after.attached.get(table) else {
            panic!("{context}: attached {table} missing after reload");
        };
        assert_eq!(
            owners.len(),
            other_owners.len(),
            "{context}: attached {table} owners"
        );
        for (key, records) in owners {
            let Some(other_records) = other_owners.get(key) else {
                panic!("{context}: attached {table}/{key} missing after reload");
            };
            assert!(
                records == other_records,
                "{context}: attached {table}/{key} differs after reload"
            );
        }
    }
    assert_eq!(
        before.map_documents.len(),
        after.map_documents.len(),
        "{context}: map count"
    );
    for (key, map) in &before.map_documents {
        let Some(other) = after.map_documents.get(key) else {
            panic!("{context}: map {key} missing after reload");
        };
        if map != other {
            panic!("{context}: map {key}: {}", map_difference(map, other));
        }
    }
    assert_eq!(before.quests.len(), after.quests.len(), "{context}: quests");
    for (key, quest) in &before.quests {
        let Some(other) = after.quests.get(key) else {
            panic!("{context}: quest {key} missing after reload");
        };
        if quest != other {
            panic!(
                "{context}: quest {key}: source differs (dialect {:?} vs {:?}, {} vs {} chars)",
                quest.dialect,
                other.dialect,
                quest.text.chars().count(),
                other.text.chars().count()
            );
        }
    }
    assert_eq!(before.quest_meta, after.quest_meta, "{context}: quest meta");
    assert_keyed_equal(
        &format!("{context}: client files"),
        &before.client_files,
        &after.client_files,
    );
    assert!(before.graphics == after.graphics, "{context}: graphics");
    assert!(before.lock == after.lock, "{context}: id lock");
    assert!(before.formulas == after.formulas, "{context}: formulas");
    assert!(
        before.quest_catalog_override == after.quest_catalog_override,
        "{context}: quest catalog override"
    );
}

fn check_save_reload(h: &mut Harness<App>) {
    let Some(root) = h.app().open.as_ref().map(|open| open.path.clone()) else {
        return;
    };
    let root_string = root.to_string_lossy().into_owned();
    // Invalid input typed by the fuzzer stays in its field and blocks Save
    // (W6 S10); cancel it as a user pressing Esc would before saving the rest.
    let pending: Vec<(DocKey, FieldPath)> = h
        .app()
        .documents
        .iter()
        .filter_map(|document| {
            let editor = document.editor.as_ref()?;
            let paths: Vec<FieldPath> = editor.field_errors.keys().cloned().collect();
            (!paths.is_empty()).then(|| {
                paths
                    .into_iter()
                    .map(|path| (document.key.clone(), path))
                    .collect::<Vec<_>>()
            })
        })
        .flatten()
        .collect();
    for (doc, path) in pending {
        h.send(Msg::Editor(EditorMsg::CancelField { doc, path }));
    }
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(
        h.find::<Button<Msg>>("OK").is_none() && h.app().open.is_some(),
        "saving the writable fixture failed unexpectedly (open={})",
        h.app().open.is_some()
    );
    {
        let form = h.app().form;
        let dirty_docs: Vec<DocKey> = h
            .app()
            .documents
            .iter()
            .filter(|document| document.dirty)
            .map(|document| document.key.clone())
            .collect();
        assert!(
            dirty_docs.is_empty(),
            "{dirty_docs:?}: documents remain dirty after Save"
        );
        let caption = h
            .ui()
            .form_caption(form)
            .expect("main form caption")
            .to_owned();
        assert!(
            !caption.ends_with(" *"),
            "window title keeps dirty marker after Save: {caption}"
        );
        assert!(
            !h.app()
                .open
                .as_ref()
                .expect("project open")
                .project
                .is_dirty(),
            "project remains dirty after Save"
        );
    }
    let before = h.app().open.as_ref().expect("project open").project.clone();
    let loaded = Project::load(&NativeFs, &root_string).expect("reload saved project");
    project_data_equal(&before, &loaded, "save → reload");
    assert!(!loaded.is_dirty(), "reloaded project is clean");
}

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

fn exercise_random(label: &str, kind: FixtureKind, seed: u64, steps: usize) -> bool {
    let Some(fixture) = create_fixture(label, kind) else {
        return false;
    };
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &fixture.project_dir, Duration::from_secs(60));
    let project = h.app().open.as_ref().expect("project open").project.clone();
    let ctx = RobustCtx::new(fixture.project_dir.clone(), &project);
    let mut rng = RobustRng::new(seed);
    let context = std::cell::RefCell::new(String::from("start"));
    let check_interval = if steps <= 500 { 60 } else { 250 };
    let mut next_check = check_interval;
    for step in 0..steps {
        *context.borrow_mut() = format!("step {step}: planning");
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let action = choose_action(&mut h, &mut rng);
            *context.borrow_mut() = format!("step {step}: {action:?}");
            perform_action(&mut h, &mut rng, &ctx, &action);
            assert_invariants(&mut h);
            if step + 1 >= next_check
                && !dialog_is_open(&h)
                && h.app().open.is_some()
                && h.app().pending_load.is_none()
            {
                *context.borrow_mut() = format!("step {step}: save/reload after {action:?}");
                check_save_reload(&mut h);
                next_check = step + 1 + check_interval;
            }
        }));
        if let Err(payload) = result {
            let message = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_else(|| "non-string panic".to_owned());
            panic!(
                "random robustness failure (fixture={label}, seed={seed}, step={step}, context={}): {message}",
                context.borrow()
            );
        }
    }
    let stray = std::env::current_dir()
        .map(|cwd| cwd.join("New Project"))
        .ok()
        .filter(|path| path.exists());
    assert!(
        stray.is_none(),
        "random UI actions created a project outside the fixture: {stray:?}"
    );
    true
}

#[test]
fn robustness_random_ui_smoke_real_project() {
    if eostudio_testdata::server().is_none() || eostudio_testdata::client().is_none() {
        eprintln!("skipping robustness_random_ui_smoke_real_project: test data is missing");
        return;
    }
    assert!(exercise_random(
        "robust-smoke-real",
        FixtureKind::Real,
        0x5eed_0001,
        300,
    ));
}

#[test]
fn robustness_random_ui_smoke_empty_project() {
    assert!(exercise_random(
        "robust-smoke-empty",
        FixtureKind::Empty,
        0x5eed_0002,
        300,
    ));
}

#[test]
#[ignore = "long seeded UI fuzz; run with --release -- --ignored"]
fn robustness_random_ui_long() {
    let seeds: usize = std::env::var("EOSTUDIO_ROBUST_SEEDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(50);
    let steps: usize = std::env::var("EOSTUDIO_ROBUST_STEPS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2000);
    let start_seed: u64 = std::env::var("EOSTUDIO_ROBUST_START_SEED")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1);
    let have_real = eostudio_testdata::server().is_some() && eostudio_testdata::client().is_some();
    let threads: usize = std::env::var("EOSTUDIO_ROBUST_THREADS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
                .clamp(1, 8)
        })
        .max(1);
    let jobs: Vec<(u64, FixtureKind)> = (0..seeds)
        .map(|index| {
            let seed = start_seed + index as u64;
            let kind = if have_real && index % 2 == 0 {
                FixtureKind::Real
            } else {
                FixtureKind::Empty
            };
            (seed, kind)
        })
        .collect();
    let queue = std::sync::Mutex::new(jobs);
    let failures = std::sync::Mutex::new(Vec::<String>::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().expect("seed queue").pop();
                    let Some((seed, kind)) = next else {
                        break;
                    };
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        exercise_random(&format!("robust-long-{seed}"), kind, seed, steps)
                    }));
                    match result {
                        Ok(true) => {}
                        Ok(false) => failures
                            .lock()
                            .expect("failure list")
                            .push(format!("seed {seed}: fixture unavailable")),
                        Err(payload) => {
                            let message = payload
                                .downcast_ref::<String>()
                                .cloned()
                                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                                .unwrap_or_else(|| "non-string panic".to_owned());
                            failures
                                .lock()
                                .expect("failure list")
                                .push(format!("seed {seed}: {message}"));
                        }
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().expect("failure list");
    assert!(
        failures.is_empty(),
        "{} long-run seed(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ---------------------------------------------------------------------------
// Focused robustness regression tests
// ---------------------------------------------------------------------------

fn robust_key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn write_robust_project(dir: &Path, project_name: &str, items: &[(&str, &str)]) {
    let mut project = Project::from_preset("0.3.x", project_name).expect("create preset project");
    let schema = project.schema("items").expect("items schema").clone();
    for (index, (name, display)) in items.iter().enumerate() {
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str((*display).to_owned()));
        let key = robust_key(name);
        project.insert_record("items", key.clone(), record);
        project
            .lock
            .insert_if_missing("items", key, (index + 1) as u32)
            .expect("lock item id");
    }
    project.mark_lock_dirty();
    let root = dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
}

fn robust_item_name(h: &Harness<App>, item: &str) -> Option<String> {
    let project = &h.app().open.as_ref()?.project;
    match project
        .tables
        .get("items")?
        .get(&robust_key(item))?
        .get("name")
    {
        Some(Value::Str(name)) => Some(name.clone()),
        _ => None,
    }
}

fn robust_click_dialog_button(h: &mut Harness<App>, caption: &str) {
    let button = h
        .find::<Button<Msg>>(caption)
        .unwrap_or_else(|| panic!("dialog button {caption:?} is visible"));
    h.click_widget(button);
    let _ = h.render();
}

fn robust_open_item(h: &mut Harness<App>, item: &str) -> DocKey {
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: robust_key(item),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    doc
}

#[test]
fn robustness_switching_projects_prompts_save_dont_save_cancel() {
    let temp = TempDir::new("robust-switch");
    let config = temp.path.join("config");
    let dir_a = temp.path.join("project-a");
    let dir_b = temp.path.join("project-b");
    let new_dir = temp.path.join("brand-new-project");
    fs::create_dir_all(&config).expect("create config");
    write_robust_project(&dir_a, "Project A", &[("sword", "Sword")]);
    write_robust_project(&dir_b, "Project B", &[("shield", "Shield")]);
    let _hooks = TestHooks::set(Some(config), Some(dir_a.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &dir_a, Duration::from_secs(30));

    let doc = robust_open_item(&mut h, "sword");
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Unsaved A".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    assert_eq!(robust_item_name(&h, "sword").as_deref(), Some("Unsaved A"));

    // Recent list while dirty: Cancel (Esc) keeps the current project and its edit.
    h.send(Msg::Menu(MenuMsg::OpenRecent(dir_b.clone())));
    let _ = h.render();
    assert!(
        h.find::<Button<Msg>>("Save").is_some()
            && h.find::<Button<Msg>>("Don't Save").is_some()
            && h.find::<Button<Msg>>("Cancel").is_some(),
        "switching projects asks Save / Don't Save / Cancel"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().open.as_ref().is_some_and(|open| open.path == dir_a),
        "Cancel keeps the current project open"
    );
    assert_eq!(robust_item_name(&h, "sword").as_deref(), Some("Unsaved A"));
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| document.dirty),
        "Cancel keeps unsaved edits"
    );

    // Don't Save switches to B and leaves A on disk untouched.
    h.send(Msg::Menu(MenuMsg::OpenRecent(dir_b.clone())));
    let _ = h.render();
    robust_click_dialog_button(&mut h, "Don't Save");
    wait_for_project_open(&mut h, &dir_b, Duration::from_secs(30));
    assert_eq!(robust_item_name(&h, "shield").as_deref(), Some("Shield"));
    assert!(h.app().documents.is_empty(), "old documents were discarded");
    let disk_a = fs::read_to_string(dir_a.join("items/sword.toml")).expect("read A on disk");
    assert!(disk_a.contains("Sword") && !disk_a.contains("Unsaved A"));

    // Edit B, then Save switches away only after writing B to disk.
    let doc_b = robust_open_item(&mut h, "shield");
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc_b.clone(),
        path: FieldPath::new("name"),
        value: "Saved B".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::OpenRecent(dir_a.clone())));
    let _ = h.render();
    assert!(h.find::<Button<Msg>>("Save").is_some());
    robust_click_dialog_button(&mut h, "Save");
    wait_for_project_open(&mut h, &dir_a, Duration::from_secs(30));
    let disk_b = fs::read_to_string(dir_b.join("items/shield.toml")).expect("read B on disk");
    assert!(
        disk_b.contains("Saved B"),
        "Save wrote the unsaved edit before switching: {disk_b}"
    );
    assert_eq!(robust_item_name(&h, "sword").as_deref(), Some("Sword"));

    // Open Project dialog while dirty asks too; Cancel keeps the current project.
    let doc = robust_open_item(&mut h, "sword");
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: "Dirty A2".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::OpenProject));
    let _ = h.render();
    h.send(Msg::Project(ProjectMsg::OpenDialogPath(
        dir_b.to_string_lossy().into_owned(),
    )));
    h.send(Msg::Project(ProjectMsg::OpenDialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(
        h.find::<Button<Msg>>("Save").is_some(),
        "Open Project from the dialog asks before switching"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().open.as_ref().is_some_and(|open| open.path == dir_a));
    assert_eq!(robust_item_name(&h, "sword").as_deref(), Some("Dirty A2"));

    // New Project while dirty asks before creating anything; Cancel creates no folder.
    h.send(Msg::Menu(MenuMsg::NewProject));
    let _ = h.render();
    h.send(Msg::Work(WorkMsg::NewProjectFolder(
        new_dir.to_string_lossy().into_owned(),
    )));
    h.send(Msg::Work(WorkMsg::NewProjectName("Brand New".to_owned())));
    h.send(Msg::Work(WorkMsg::NewProjectResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(
        h.find::<Button<Msg>>("Save").is_some(),
        "New Project asks before replacing a dirty project"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(
        !new_dir.exists(),
        "Cancel must not create the new project folder"
    );
    assert_eq!(robust_item_name(&h, "sword").as_deref(), Some("Dirty A2"));
}

#[test]
fn robustness_non_closable_welcome_and_start_tabs_have_no_close_glyph() {
    let temp = TempDir::new("robust-closable-tabs");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    write_robust_project(&project_dir, "Closable Tabs", &[("sword", "Sword")]);
    {
        let _hooks = TestHooks::set(Some(config.clone()), None);
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        let _ = h.render();
        let dock = h.app().dock;
        let welcome = crate::shell::welcome::WELCOME_ID;
        assert!(h.app().welcome_panel.is_some());
        assert!(
            h.ui()[dock].tab_rect(welcome).is_some(),
            "Welcome is a document tab"
        );
        assert_eq!(
            h.ui()[dock].tab_close_rect(welcome),
            None,
            "Welcome has no per-tab close glyph"
        );
    }
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
    let dock = h.app().dock;
    let start = crate::shell::welcome::EMPTY_WORKSPACE_ID;
    assert!(h.app().empty_panel.is_some());
    assert!(h.ui()[dock].tab_rect(start).is_some());
    assert_eq!(
        h.ui()[dock].tab_close_rect(start),
        None,
        "Start placeholder has no per-tab close glyph"
    );
}

#[test]
fn robustness_external_malformed_unreadable_and_deleted_record_files() {
    let temp = TempDir::new("robust-external");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    write_robust_project(
        &project_dir,
        "External Files",
        &[("sword", "Sword"), ("shield", "Shield")],
    );
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
    let doc = robust_open_item(&mut h, "sword");
    let path = project_dir.join("items/sword.toml");

    // A malformed record TOML on disk becomes a broken file: reported plainly
    // in Output and Problems, removed from the editable model, no modal.
    fs::write(&path, "name = \"unterminated\n[broken\n").expect("write malformed TOML");
    h.send(Msg::Watch(WatchMsg::Changed {
        paths: vec!["items/sword.toml".to_owned()],
    }));
    let _ = h.render();
    assert_eq!(robust_item_name(&h, "sword"), None);
    assert!(
        h.app()
            .open
            .as_ref()
            .is_some_and(|open| open.project.broken_file("items/sword.toml").is_some()),
        "broken record is listed"
    );
    wait_for_problems(&mut h, Duration::from_secs(10), |h| {
        h.app()
            .problem_state
            .view
            .iter()
            .any(|row| row.problem.code == eostudio_core::validate::BROKEN_FILE)
    });
    assert!(
        h.app()
            .problem_state
            .view
            .iter()
            .any(|row| row.problem.code == eostudio_core::validate::BROKEN_FILE),
        "broken record appears in Problems"
    );
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Reload failed") && line.contains("items/sword.toml")),
        "malformed reload error is logged plainly: {:?}",
        h.app()
            .output_lines
            .iter()
            .filter(|line| line.contains("Reload"))
            .collect::<Vec<_>>()
    );
    assert!(
        h.find::<Button<Msg>>("OK").is_none(),
        "a background reload error does not break the UI with a modal"
    );
    let _ = doc;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000))
            .expect("make record unreadable");
        h.send(Msg::Watch(WatchMsg::Changed {
            paths: vec!["items/sword.toml".to_owned()],
        }));
        let _ = h.render();
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o644));
        assert_eq!(robust_item_name(&h, "sword"), None);
        assert!(
            h.app()
                .output_lines
                .iter()
                .filter(|line| line.contains("Reload failed") && line.contains("items/sword.toml"))
                .count()
                >= 2,
            "unreadable reload error is logged plainly"
        );
    }

    // Deleting the file externally removes the record and closes the clean document.
    fs::remove_file(&path).expect("delete record file");
    h.send(Msg::Watch(WatchMsg::Changed {
        paths: vec!["items/sword.toml".to_owned()],
    }));
    let _ = h.render();
    assert_eq!(robust_item_name(&h, "sword"), None);
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "deleted record's clean document closes"
    );
    assert_eq!(robust_item_name(&h, "shield").as_deref(), Some("Shield"));
}

#[test]
fn robustness_opening_project_with_malformed_record_toml_loads_the_rest_and_lists_it() {
    let temp = TempDir::new("robust-malformed-open");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    write_robust_project(
        &project_dir,
        "Broken On Disk",
        &[("sword", "Sword"), ("shield", "Shield")],
    );
    let bad = project_dir.join("items/sword.toml");
    fs::write(&bad, "name = not_a_string\n").expect("write malformed record");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
    let _ = h.render();
    let open = h.app().open.as_ref().expect("project still opens");
    assert!(open.project.tables["items"].contains_key(&Key::new("shield").unwrap()));
    assert!(!open.project.tables["items"].contains_key(&Key::new("sword").unwrap()));
    assert!(open.project.broken_file("items/sword.toml").is_some());
    assert!(
        h.app()
            .problem_state
            .view
            .iter()
            .any(|row| row.problem.code == eostudio_core::validate::BROKEN_FILE),
        "broken record is listed in Problems"
    );
    assert!(h.find::<Button<Msg>>("OK").is_none(), "no blocking dialog");
}

#[test]
fn robustness_missing_graphics_does_not_crash_editors_or_maps() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping robustness_missing_graphics_does_not_crash_editors_or_maps: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping robustness_missing_graphics_does_not_crash_editors_or_maps: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("robust-missing-gfx");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_map_with_ground(&project)
        .or_else(|| find_town_map(&project))
        .expect("a map");
    let item_key = first_record_with_name(&project).1;
    let npc_key = project
        .tables
        .get("npcs")
        .and_then(|npcs| npcs.keys().next().cloned())
        .expect("an NPC");
    let gfx_file = project
        .graphics
        .files
        .keys()
        .next()
        .cloned()
        .expect("a graphics file");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(60));
    // Remove the whole graphics folder while the project is open, then keep using it.
    let gfx_dir = project_dir.join("gfx");
    if gfx_dir.exists() {
        fs::remove_dir_all(&gfx_dir).expect("remove graphics folder");
    }
    h.send(Msg::Watch(WatchMsg::Changed {
        paths: vec!["gfx".to_owned()],
    }));
    let _ = h.render();
    for doc in [
        DocKey::Record {
            table: "items".to_owned(),
            key: item_key,
        },
        DocKey::Record {
            table: "npcs".to_owned(),
            key: npc_key,
        },
        DocKey::Map(map_key),
        DocKey::Gfx(gfx_file),
    ] {
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        assert!(
            h.app().documents.iter().any(|document| document.key == doc),
            "document {doc:?} still opens without graphics"
        );
    }
    // A save still works and does not resurrect/crash on missing graphics.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(h.app().open.is_some());
    assert!(
        h.find::<Button<Msg>>("OK").is_none(),
        "saving without graphics does not raise an error dialog"
    );
}

#[cfg(unix)]
#[test]
fn robustness_read_only_project_reports_save_failure_and_keeps_edits() {
    use std::os::unix::fs::PermissionsExt;
    struct RestoreModes(Vec<(PathBuf, u32)>);
    impl Drop for RestoreModes {
        fn drop(&mut self) {
            for (path, mode) in &self.0 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(*mode));
            }
        }
    }
    let temp = TempDir::new("robust-readonly");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    write_robust_project(&project_dir, "Read Only", &[("sword", "Sword")]);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
    let doc = robust_open_item(&mut h, "sword");
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Edited In Read Only".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let before = fs::read_to_string(project_dir.join("items/sword.toml")).expect("read before");
    let mut restore = Vec::new();
    for path in [
        project_dir.clone(),
        project_dir.join("items"),
        project_dir.join("items/sword.toml"),
    ] {
        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        restore.push((path.clone(), mode));
    }
    let _restore = RestoreModes(restore);
    fs::set_permissions(
        project_dir.join("items/sword.toml"),
        fs::Permissions::from_mode(0o444),
    )
    .expect("make record read-only");
    fs::set_permissions(project_dir.join("items"), fs::Permissions::from_mode(0o555))
        .expect("make items folder read-only");
    fs::set_permissions(&project_dir, fs::Permissions::from_mode(0o555))
        .expect("make project folder read-only");
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0),
        Some("Save failed"),
        "save failure is shown in the status bar"
    );
    assert!(
        h.find::<Button<Msg>>("OK").is_some(),
        "save failure opens a plain error dialog"
    );
    let labels: Vec<String> = h
        .widgets::<Label>()
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Could not save the project")),
        "save error dialog is plain language: {labels:?}"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| document.dirty),
        "failed save keeps the document dirty"
    );
    assert_eq!(
        robust_item_name(&h, "sword").as_deref(),
        Some("Edited In Read Only"),
        "failed save keeps the edit in memory"
    );
    let after = fs::read_to_string(project_dir.join("items/sword.toml")).expect("read after");
    assert_eq!(before, after, "failed save does not alter the file");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    // Closing with Save also keeps the project open when the save fails.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    robust_click_dialog_button(&mut h, "Save");
    let _ = h.render();
    assert!(
        h.app().open.is_some(),
        "failed save during Close Project keeps the project open"
    );
    assert_eq!(
        robust_item_name(&h, "sword").as_deref(),
        Some("Edited In Read Only")
    );
}

#[cfg(unix)]
#[test]
fn r5_async_failed_save_with_waiting_exit_keeps_project_open_and_unwritten_dirty() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    struct RestoreModes(Vec<(PathBuf, u32)>);
    impl Drop for RestoreModes {
        fn drop(&mut self) {
            for (path, mode) in &self.0 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(*mode));
            }
        }
    }
    let temp = TempDir::new("r5-async-readonly");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    {
        let mut project = Project::from_preset("0.3.x", "Read Only Async").expect("preset");
        let schema = project.schema("items").expect("items schema").clone();
        let mut item = blank_record(&schema);
        item.insert("name".into(), Value::Str("Sword".into()));
        let item_key = robust_key("sword");
        project.insert_record("items", item_key.clone(), item);
        project
            .lock
            .insert_if_missing("items", item_key, 1)
            .expect("lock");
        project.insert_quest(
            robust_key("q1"),
            eostudio_core::project::QuestSource {
                dialect: eostudio_core::project::QuestDialect::Original,
                text: "state Start\n{\n}\n".to_owned(),
            },
        );
        project.mark_lock_dirty();
        let root = project_dir.to_string_lossy().into_owned();
        project.save(&NativeFs, &root).expect("initial save");
    }
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
    let doc = robust_open_item(&mut h, "sword");
    let quest = DocKey::Quest(robust_key("q1"));
    h.send(Msg::Document(DocumentMsg::Open(quest.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Edited In Read Only".to_owned(),
        coalesce: false,
    }));
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: quest,
        text: "state Start\n{\n\taction End()\n}\n".to_owned(),
    }));
    let _ = h.render();
    let before = fs::read_to_string(project_dir.join("items/sword.toml")).expect("item file");
    let mut restore = Vec::new();
    for path in [project_dir.clone(), project_dir.join("items")] {
        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        restore.push((path.clone(), mode));
    }
    let _restore = RestoreModes(restore);
    fs::set_permissions(project_dir.join("items"), fs::Permissions::from_mode(0o555))
        .expect("items read only");
    fs::set_permissions(&project_dir, fs::Permissions::from_mode(0o555))
        .expect("project read only");
    let hold = Arc::new(AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    robust_click_dialog_button(&mut h, "Save");
    hold.store(false, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0),
        Some("Save failed"),
        "the failure is reported"
    );
    assert!(
        h.app().open.is_some(),
        "a failed save with Exit waiting keeps the project open"
    );
    assert!(
        h.form_state(h.app().form).is_some(),
        "the app stays open after a failed save"
    );
    let labels: Vec<String> = h
        .widgets::<Label>()
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Could not save the project")
                && label.contains("Edited In Read Only")),
        "the message names the file: {labels:?}"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| document.dirty),
        "the failed item stays dirty"
    );
    assert!(
        h.app().open.as_ref().unwrap().project.is_dirty(),
        "the project stays dirty"
    );
    assert_eq!(
        fs::read_to_string(project_dir.join("items/sword.toml")).expect("item file"),
        before,
        "the failed file is unchanged on disk"
    );
}

#[test]
fn robustness_map_entity_defaults_use_reference_aware_values() {
    let project = Project::from_preset("0.3.x", "Entity Defaults").expect("create preset");
    let schema = project.map_schema().expect("maps schema").clone();
    let chests = schema.entity_layer("chests").expect("chests layer");
    let record = eostudio_core::map_model::entity_record(&schema, "chests", &[]);
    let item_field = chests
        .fields
        .iter()
        .find(|field| field.name == "item")
        .expect("item field");
    assert_eq!(
        record.get(&item_field.name),
        Some(&Value::Ref(RefValue::None)),
        "new chest defaults to (none), not Int(0)"
    );
    let mut document = eostudio_core::map_model::MapDocument::empty(&schema);
    document
        .entity_layers
        .entry("chests".to_owned())
        .or_default()
        .push(record);
    let text = document.to_toml(&schema);
    let parsed =
        eostudio_core::map_model::MapDocument::from_toml(&schema, &text).expect("parse map TOML");
    assert_eq!(
        parsed, document,
        "new entity defaults survive save → reload"
    );
}

#[test]
fn robustness_polymorphic_reference_survives_type_change_and_reload() {
    let temp = TempDir::new("robust-poly-ref");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let mut project = Project::from_preset("0.3.x", "Poly Ref").expect("create preset");
    let shop_schema = project.schema("shops").expect("shops schema").clone();
    let shop_key = robust_key("test_shop");
    let mut shop = blank_record(&shop_schema);
    shop.insert("name".into(), Value::Str("Test Shop".to_owned()));
    project.insert_record("shops", shop_key.clone(), shop);
    project
        .lock
        .insert_if_missing("shops", shop_key.clone(), 7)
        .expect("lock shop");
    let npc_schema = project.schema("npcs").expect("npcs schema").clone();
    let npc_type = npc_schema.enum_def("NpcType").expect("NpcType enum");
    let shop_variant = npc_type
        .values
        .keys()
        .find(|name| name.eq_ignore_ascii_case("shop"))
        .cloned()
        .expect("Shop variant");
    let passive_variant = npc_type
        .values
        .keys()
        .find(|name| name.eq_ignore_ascii_case("passive"))
        .cloned()
        .expect("Passive variant");
    let passive_row = npc_type
        .values
        .keys()
        .position(|name| name == &passive_variant)
        .expect("Passive row");
    let npc_key = robust_key("poly_npc");
    let mut npc = blank_record(&npc_schema);
    npc.insert("name".into(), Value::Str("Poly NPC".to_owned()));
    npc.insert("type".into(), Value::Enum(shop_variant));
    npc.insert(
        "behavior_id".into(),
        Value::Ref(RefValue::Key(shop_key.clone())),
    );
    project.insert_record("npcs", npc_key.clone(), npc);
    project
        .lock
        .insert_if_missing("npcs", npc_key.clone(), 3)
        .expect("lock npc");
    project.mark_lock_dirty();
    project.mark_record_dirty("npcs", &npc_key);
    project.mark_record_dirty("shops", &shop_key);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: FieldPath::new("type"),
        row: passive_row,
    }));
    let _ = h.render();
    let behavior = h.app().open.as_ref().expect("project open").project.tables["npcs"][&npc_key]
        .get("behavior_id")
        .cloned();
    assert_eq!(
        behavior,
        Some(Value::Int(7)),
        "switching to Passive converts the reference key to its numeric id"
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(
        h.find::<Button<Msg>>("OK").is_none(),
        "save after type change succeeds"
    );
    let reopened = Project::load(&NativeFs, &root).expect("reload project after type change");
    assert_eq!(
        reopened.tables["npcs"][&npc_key].get("behavior_id"),
        Some(&Value::Int(7))
    );
    // Changing back to Shop converts the numeric value to a dangling reference id, which
    // serialises as an integer and parses back as the same canonical value.
    let shop_row = npc_type
        .values
        .keys()
        .position(|name| name.eq_ignore_ascii_case("shop"))
        .expect("Shop row");
    h.send(Msg::Editor(EditorMsg::Enum {
        doc,
        path: FieldPath::new("type"),
        row: shop_row,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let reopened = Project::load(&NativeFs, &root).expect("reload after switching back");
    assert_eq!(
        reopened.tables["npcs"][&npc_key].get("behavior_id"),
        Some(&Value::Ref(RefValue::Dangling(7)))
    );
}

#[test]
fn robustness_record_editor_layout_survives_hidden_resize_and_dock_changes() {
    let temp = TempDir::new("robust-record-layout");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    write_robust_project(
        &project_dir,
        "Layout Project",
        &[("sword", "Sword"), ("shield", "Shield")],
    );
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
    let sword = robust_open_item(&mut h, "sword");
    let _shield = robust_open_item(&mut h, "shield");
    // sword is hidden while the window shrinks to 640x480.
    let form = h.app().form;
    h.ui().set_form_size(form, 640, 480);
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Activate(sword.clone())));
    let _ = h.render();
    let _ = h.render();
    let editor = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sword)
        .and_then(|document| document.editor.clone())
        .expect("sword editor");
    assert!(
        editor.layout_violations(h.ui(), 4).is_empty(),
        "record editor fits after hidden resize to 640x480: {:#?}",
        editor.layout_violations(h.ui(), 4)
    );
    // Resize back up and toggle the Project dock while the editor is active.
    h.ui().set_form_size(form, 1920, 1080);
    let _ = h.render();
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Project)));
    let _ = h.render();
    let _ = h.render();
    let editor = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sword)
        .and_then(|document| document.editor.clone())
        .expect("sword editor");
    assert!(
        editor.layout_violations(h.ui(), 4).is_empty(),
        "record editor relayouts when a dock panel changes width: {:#?}",
        editor.layout_violations(h.ui(), 4)
    );
}

fn run_large_fill(
    label: &str,
) -> (
    Duration,
    TempDir,
    TestHooks,
    Harness<App>,
    DocKey,
    Key,
    usize,
    usize,
) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let mut project = Project::from_preset("0.3.x", "Fill Limit").expect("create preset");
    let schema = project.map_schema().expect("maps schema").clone();
    let map_key = robust_key("big_map");
    let mut map = eostudio_core::map_model::MapDocument::empty(&schema);
    eostudio_core::map_model::set_map_size(&mut map, &schema, 100, 100);
    eostudio_core::map_model::set_map_name(&mut map, &schema, "Big Map");
    project.map_documents.insert(map_key.clone(), map);
    project.mark_map_dirty(&map_key);
    project
        .lock
        .insert_if_missing("maps", map_key.clone(), 1)
        .expect("lock map");
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
    let doc = DocKey::Map(map_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    // Entity-layer Fill only fills inside a selection; select the whole map
    // with synthetic Select-tool drag events before timing the bulk fill.
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetTool(Tool::Select),
    }));
    let _ = h.render();
    let (p0, p1) = {
        let map = m47_v1_map_doc(&h, &doc).expect("map doc");
        (
            map.tile_screen_point((0, 0)),
            map.tile_screen_point((100, 100)),
        )
    };
    for (kind, point, left) in [
        (bevel::MouseKind::Down(bevel::MouseButton::Left), p0, true),
        (bevel::MouseKind::Move, p1, true),
        (bevel::MouseKind::Up(bevel::MouseButton::Left), p1, false),
    ] {
        h.send(Msg::Map(MapMsg::Mouse {
            doc: doc.clone(),
            event: bevel::MouseEvent {
                kind,
                position: Point::new(point.0, point.1),
                buttons: bevel::MouseButtons {
                    left,
                    ..bevel::MouseButtons::default()
                },
                modifiers: Modifiers::NONE,
                clicks: 1,
            },
        }));
    }
    let _ = h.render();
    assert_eq!(
        m47_v1_map_doc(&h, &doc)
            .expect("map doc")
            .edit
            .selection
            .map(|selection| (selection.x0, selection.y0, selection.x1, selection.y1)),
        Some((0, 0, 100, 100)),
        "whole map selected for entity fill"
    );
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetActiveLayer(LayerId::Entity("doors".to_owned())),
    }));
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetTool(Tool::Fill),
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some((10, 10)),
    }));
    let _ = h.render();
    let undo_before = doc_index(&h, &doc);
    let undo_len = h.app().documents[undo_before].undo.len();
    let map = m47_v1_map_doc(&h, &doc).expect("map doc");
    let rect = h.widget_rect(map.viewport).expect("viewport");
    let (sx, sy) = map.tile_screen_point((10, 10));
    let started = Instant::now();
    h.click(Point::new(rect.x + sx, rect.y + sy));
    let elapsed = started.elapsed();
    let _ = h.render();
    (elapsed, temp, hooks, h, doc, map_key, undo_before, undo_len)
}

fn assert_large_fill_state(h: &Harness<App>, map_key: &Key, undo_before: usize, undo_len: usize) {
    let map = &h.app().open.as_ref().expect("open").project.map_documents[map_key];
    assert_eq!(
        map.entity_layers.get("doors").map(Vec::len).unwrap_or(0),
        101 * 101,
        "the whole 101×101 map is filled"
    );
    assert!(
        h.app().open.as_ref().expect("open").project.is_dirty(),
        "the bulk fill dirties the project"
    );
    assert_eq!(
        h.app().documents[undo_before].undo.len(),
        undo_len + 1,
        "the bulk fill is one undo step"
    );
}

#[test]
fn robustness_large_fill_completes_quickly_in_one_undo_step() {
    let (_elapsed, _temp, _hooks, mut h, _doc, map_key, undo_before, undo_len) =
        run_large_fill("robust-fill-limit");
    assert_large_fill_state(&h, &map_key, undo_before, undo_len);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let map = &h.app().open.as_ref().expect("open").project.map_documents[&map_key];
    assert!(
        map.entity_layers
            .get("doors")
            .is_none_or(|records| records.is_empty()),
        "undo removes the bulk fill"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_large_fill_completes_quickly_in_one_undo_step() {
    let (elapsed, _temp, _hooks, h, _doc, map_key, undo_before, undo_len) =
        run_large_fill("perf-large-fill-limit");
    assert_large_fill_state(&h, &map_key, undo_before, undo_len);
    perf_budget(
        "large fill one undo step",
        elapsed.as_secs_f64() * 1000.0,
        5000.0,
        false,
    );
}

#[test]
fn robustness_review_screenshots_at_review_sizes() {
    let temp = TempDir::new("robust-shots");
    let config = temp.path.join("config");
    let project_a = temp.path.join("project-a");
    let project_b = temp.path.join("project-b");
    fs::create_dir_all(&config).expect("create config");
    write_robust_project(&project_a, "Robust Review", &[("sword", "Sword")]);
    write_robust_project(&project_b, "Other Project", &[("shield", "Shield")]);
    {
        let _hooks = TestHooks::set(Some(config.clone()), None);
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        let _ = h.render();
        save_app_screenshot(&mut h, "ux-robust-welcome-1024.png");
    }
    for (width, height) in [(1024, 768), (1920, 1080), (2560, 1440), (640, 480)] {
        let _hooks = TestHooks::set(Some(config.clone()), Some(project_a.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        wait_for_project_open(&mut h, &project_a, Duration::from_secs(30));
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        let _ = h.render();
        let _doc = robust_open_item(&mut h, "sword");
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-robust-editor-{width}.png"));
    }
    {
        let _hooks = TestHooks::set(Some(config), Some(project_a.clone()));
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        wait_for_project_open(&mut h, &project_a, Duration::from_secs(30));
        let doc = robust_open_item(&mut h, "sword");
        h.send(Msg::Editor(EditorMsg::Str {
            doc,
            path: FieldPath::new("name"),
            value: "Unsaved Sword".to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
        let _ = h.render();
        save_app_screenshot(&mut h, "ux-robust-switch-prompt-1024.png");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    }
}

#[test]
fn robustness_long_reference_caption_fits_field_width() {
    let temp = TempDir::new("robust-ref-caption");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let mut project = Project::from_preset("0.3.x", "Long Ref").expect("create preset");
    let class_schema = project.schema("classes").expect("classes schema").clone();
    let class_key = robust_key("very_long_class");
    let mut class = blank_record(&class_schema);
    class.insert(
        "name".into(),
        Value::Str("A remarkably long character class name that cannot fit in a field".to_owned()),
    );
    project.insert_record("classes", class_key.clone(), class);
    project
        .lock
        .insert_if_missing("classes", class_key.clone(), 2)
        .expect("lock class");
    let item_schema = project.schema("items").expect("items schema").clone();
    let weapon = item_schema
        .enum_def("ItemType")
        .and_then(|definition| {
            definition
                .values
                .keys()
                .find(|name| name.eq_ignore_ascii_case("weapon"))
                .cloned()
        })
        .expect("Weapon variant");
    let item_key = robust_key("long_ref_item");
    let mut item = blank_record(&item_schema);
    item.insert("name".into(), Value::Str("Long Ref Item".to_owned()));
    item.insert("type".into(), Value::Enum(weapon));
    item.insert(
        "class_requirement".into(),
        Value::Ref(RefValue::Key(class_key)),
    );
    project.insert_record("items", item_key.clone(), item);
    project
        .lock
        .insert_if_missing("items", item_key.clone(), 1)
        .expect("lock item");
    project.mark_lock_dirty();
    project.mark_record_dirty("classes", &robust_key("very_long_class"));
    project.mark_record_dirty("items", &item_key);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
    Project::load(&NativeFs, &root).expect("long-reference fixture loads");
    for (width, height) in [(1024, 768), (640, 480)] {
        let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        wait_for_project_open(&mut h, &project_dir, Duration::from_secs(30));
        let doc = robust_open_item(&mut h, "long_ref_item");
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.clone())
            .expect("item editor");
        assert!(
            editor.layout_violations(h.ui(), 4).is_empty(),
            "long reference caption fits at {width}x{height}: {:#?}",
            editor.layout_violations(h.ui(), 4)
        );
    }
}
