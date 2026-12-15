# bevel notes for EO Studio

Verified against `/home/sorokya/Projects/EO/bevel` on 2026-12-15. `crates/bevel/...` paths and line numbers are relative to the **bevel** repository; `eostudio` paths are relative to this repository. bevel is pre-1.0 and its docs call the API a draft; re-check anything marked *(not found)*. bevel's guide is `docs/book/src/`; its design is `DESIGN.md`.

Two structural facts drive everything below: **bevel is one crate** (`../bevel/crates/bevel`), and its widget trait is sealed (`crates/bevel/src/widget.rs:900-901, 1268-1269`: "Sealed for now: it will open up for custom widgets once it settles"). EO Studio cannot implement a custom `Widget`; it composes existing widgets, or the widget is added to bevel first. EO Studio already depends on bevel with XP/Vista theme data enabled (`crates/eostudio/Cargo.toml:17`; root `Cargo.toml:36`).

## 1. App model

```rust
// crates/bevel/src/app.rs:33-42
pub trait Application: Sized + 'static {
    type Message: Send + 'static;
    fn init(ui: &mut Ui<Self::Message>) -> Self;
    fn update(&mut self, message: Self::Message, ui: &mut Ui<Self::Message>);
}
```

- `bevel::run::<App>() -> Result<(), bevel::Error>` starts the event loop (`crates/bevel/src/platform/mod.rs:67-85`). Desktop uses one native window per form; `BEVEL_VIRTUAL_WINDOWS=1` hosts every form as a virtual window in one OS window (`platform/mod.rs:6-8, 73-79`). WASM uses `run_in(element)` (`platform/mod.rs:88-96`, exported only on wasm `lib.rs:355-357`).
- `Application::Message: Send + 'static`. Zero-argument callbacks need `M: Clone` (`Button::on_click`, `button.rs:73-80`; `MenuItem::on_click`, `menu.rs:243-249`; `FormBuilder::on_close`, `app.rs:3539-3545`; `Ui::set_timer`, `app.rs:2379-2389`); value callbacks take `impl Fn(Value) -> M + 'static`.
- `Ui::form() -> FormBuilder<'_, M>` allocates a form, default 400×300 (`app.rs:498-536`). `FormBuilder`: `.caption`, `.icon(Image)` (16×16 caption system-menu icon), `.size(w,h)` (outer size incl. frame), `.position(x,y)`, `.add(w)`, `.add_to(parent,w)`, `.menu(Menu)`, `.border(BorderStyle)`, `.modal(owner)`, `.centered()`, `.maximized()`, `.on_close(msg)`, `.on_result(fn)`, `.on_context_menu(fn)`, `.ui() -> &mut Ui<M>`, `.id() -> FormId` (`app.rs:3440-3627`). `FormBuilder` holds `&mut Ui`; store `form.id()` for later use, and `form.ui()` while building it (e.g. to call `dock_tool`).
- `BorderStyle::{Sizeable (default), Dialog, ResizableDialog, ToolWindow}` (`crates/bevel/src/frame.rs:355-370`).
- `Handle<W>` is typed, `Copy`, `Eq`, `Hash` (`widget.rs:19-56`). `ui[handle] -> &mut W` panics if the widget was removed (`app.rs:3630-3653`); `ui.get(handle) -> Option<&mut W>` (`app.rs:1162-1168`). Every `ui[handle]`/`ui.get` call invalidates layout and requests repaint, so batch mutations in one borrow where possible.
- `Ui::add(parent, widget)` accepts a `FormId` or a `Container` handle (Panel/GroupBox/ScrollBox/DockPanel/DockHost/TabSheet/PageControl/TabControl); `Ui::remove(handle)` removes the widget and its children and makes handles stale (`app.rs:1110-1196`).
- Shared builders: `.bounds(x,y,w,h)`, `.anchors(..)`, `.align(..)`, `.auto_size(..)`, `.constraints(..)`, `.enabled(..)`, `.visible(..)`, `.tab_order(..)`, `.tab_stop(..)`, `.start_group(..)`, `.font(Font)`, `.font_size(u16)`, `.hint(..)` (`widget.rs:258-433`).
- **Setters are silent.** Runtime setters (`set_caption`, `set_text`, `set_rows`, `set_items`, `select`, ...) change state and repaint but never send a message; only user actions emit (`lib.rs:57-65`; `DESIGN.md` §3.5). Widget-internal state (scroll, selection, caret, tree expansion, dock layout) lives in the widget; the app syncs its model by hand.
- Closing: without `.on_close`, the platform close request closes the form; when the last form closes, the app exits (`app.rs:538-550`). With `.on_close(Msg::Exit)`, the request only sends the message; call `ui.close(form)` to close. Modal buttons use `.modal_result(ModalResult::Ok)`, `.default(true)`, `.cancel(true)` (`button.rs:83-100`); the result goes to `.on_result(fn)` (`app.rs:3608-3617`).

### Minimal app and the bundled font from outside bevel

```rust
use bevel::{Application, Button, Font, Handle, Label, Theme, Ui};

const FONT: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");

#[derive(Clone)] enum Msg { Increment }
struct App { count: i32, label: Handle<Label> }

impl Application for App {
    type Message = Msg;
    fn init(ui: &mut Ui<Msg>) -> Self {
        ui.set_font(Font::from_bytes(FONT).expect("static bundled font"));
        ui.set_theme(Theme::classic());
        let mut form = ui.form().caption("EO Studio").size(800, 600);
        let label = form.add(Label::new("0").bounds(10, 10, 100, 20));
        form.add(Button::new("&Increment").bounds(10, 40, 75, 23).on_click(Msg::Increment));
        App { count: 0, label }
    }
    fn update(&mut self, msg: Msg, ui: &mut Ui<Msg>) {
        if let Msg::Increment = msg { self.count += 1; ui[self.label].set_caption(self.count.to_string()); }
    }
}
fn main() -> Result<(), bevel::Error> { bevel::run::<App>() }
```

EO Studio's `crates/eostudio/src/main.rs:5` already embeds that font (`include_bytes!` relative to the source file: `crates/eostudio/src` → `EO/` is four `..`, then `bevel/`). Gotchas:
- bevel ships **no fonts**; `Ui::set_font` installs the fallback, and without one no text draws (`lib.rs:140-144`; `app.rs:972-983`). The `.bvf` strikes live in `../bevel/assets/fonts/`, outside the packaged crate (`assets/fonts/README.md:1-4`; `crates/bevel/Cargo.toml:15` includes only `src/**`, `themes/**`). The `include_bytes!` path therefore only works while the sibling `../bevel` checkout exists; if building standalone, copy the strike (and its licence) into EO Studio's own assets. Never copy game data.
- Assets also contain `bevel-xp-sans.bvf`, `bevel-ui-sans.bvf`, `bevel-vista-sans.bvf`, `bevel-caption-sans.bvf`, `bevel-mono.bvf`, `bevel-mono-smooth.bvf`. XP/Vista roles ask for `"bevel XP Sans"`, `"bevel Caption Sans"`, `"bevel UI Sans"`, `"bevel Vista UI Sans"` (`docs/book/src/themes.md`); register with `ui.set_theme_font("bevel XP Sans", Font::from_bytes(bytes)?)` or bevel falls back to `set_font` and warns once per family (`app.rs:885-919, 921-944`). `bevel Mono` is not a theme role; set it per widget with `Memo::font(font).font_size(10)` (`examples/ide/src/main.rs:5867-5869`). Each `.bvf` has its own licence; embedding requires shipping its licence text (Wine LGPL also needs a source offer; `assets/fonts/README.md`, distribution section). `Font::from_bytes` returns `Result<Font, Error>` (`crates/bevel/src/text/font.rs:115`).

### Themes and schemes

- Cargo features: `theme-classic` (default), `theme-xp`, `theme-vista`, `accessibility` (opt-in desktop) (`crates/bevel/Cargo.toml:17-28`). Classic drawing code is always compiled as fallback; the feature selects Classic's built-in schemes. EO Studio already enables `theme-xp` and `theme-vista`.
- `Theme::classic()` is data-less with Classic's two schemes (`theme/data.rs:1038-1059`); `Theme::xp()`/`Theme::vista()` return `Result<Theme, Error>` (`theme/data.rs:1536-1549, 1554-1558`); `Theme::load(dir)` reads `theme.ron`, `atlas.png`, `atlas.roles.png`, schemes; `Theme::from_bytes`/`include_theme!` embed (`theme/data.rs:1061-1108`; `theme/include.rs:1-24`).
- `ui.set_theme(theme)` applies the theme's default scheme and relayouts/repaints; `ui.set_scheme(scheme)` switches colours; `theme.scheme("Luna Olive Green")` selects a named scheme (`app.rs:678-697, 757-774`; `theme/data.rs:1167-1179`). `Ui::scheme()` returns the active scheme (`app.rs:967-970`).

## 2. Layout

Explicit absolute layout, no flow engine; a pass runs only on change (add/remove, resize, font/theme), never per frame (`layout.rs:19-116`; `DESIGN.md` §4).

- **Bounds**: `.bounds(x,y,w,h)` in logical pixels at 96 DPI, relative to the parent's client area (`widget.rs:260-264`). Form `.size(w,h)` is the outer window size including frame/menu (`app.rs:3456-3457`).
- **Anchors**: `Anchors::{NONE,LEFT,TOP,RIGHT,BOTTOM,ALL}` combined with `|`; default `LEFT|TOP` (`widget.rs:58-95`). Opposite anchors stretch; anchoring to neither edge keeps relative position (`widget.rs:246-255`). `set_bounds` resets the reference parent size (`widget.rs:334-339`), and `FormBuilder::size` resets it for all already-added widgets (`app.rs:3464-3468`): set `.size()` before laying out or call `set_bounds` after.
- **Align**: `Align::{None,Top,Bottom,Left,Right,Client}` (`widget.rs:97-117`). The pass always processes classes in the order **Top, Bottom, Left, Right, Client, None** (`layout.rs:30-37`), creation order within each class. Aligned widgets take space from the remaining client area; `Top`/`Bottom` keep height, `Left`/`Right` keep width, `Client` fills the rest. Anchors do not apply to aligned widgets; hidden aligned widgets take no space (`layout.rs:47-49`).
- **AutoSize/constraints**: `.auto_size(true)` uses preferred size (Label measures text, ToolBar its buttons; `layout.rs:56-60`); `Constraints { min_width, min_height, max_width, max_height }` clamps, zero max = unlimited (`widget.rs:119-143`).
- **Containers**: `Panel` (default raised 1 px bevel; `.bevel_outer(Bevel::None)` removes it) and `GroupBox` are containers; children added with `form.add_to(group, child)` / `ui.add(group, child)` use container-client coordinates (`container.rs:19-60, 199-312`). `GroupBox` places children below the caption inside the frame (`container.rs:108-116`).

```rust
let mut form = ui.form().caption("Editor").size(900, 640);
form.add(ToolBar::new().align(Align::Top));
form.add(StatusBar::new().align(Align::Bottom));
form.add(TreeView::new().align(Align::Left).bounds(0, 0, 220, 0));
form.add(Splitter::new()); // 3 px, Align::Left, resizes the aligned widget before it
let name = form.add(Edit::new("").anchors(Anchors::LEFT | Anchors::RIGHT).bounds(8, 8, 200, 21));
```

`Splitter::new()` is 3 px, `Align::Left`, with `.min_size(30)`, `.grip(bool)`, `.auto_snap(bool)` (`splitter.rs:17-77`). `Ui::widget_rect` returns outer-window coordinates; `form_rect` and `form_client_origin` expose window/client positions (`app.rs:1806-1863`; see §5 for the context-menu coordinate conversion). There is no FlowPanel/GridPanel/Margins yet (gap 15).

## 3. Menus, toolbar, status bar, shortcuts, command enabling

- `Menu<M>` is plain data (`menu.rs:31-34`): `.item`, `.separator`, `.submenu` (`menu.rs:145-183`). `MenuItem` builders: `.on_click(M)` (`M: Clone`), `.command(u64)`, `.shortcut(Shortcut)`, `.checked(bool)`, `.radio(bool)`, `.enabled(bool)`, `.image(index)`, `.default(bool)`; runtime `.set_enabled`, `.set_checked` (`menu.rs:227-363`). `Shortcut::new(key, modifiers)`, `Shortcut::key(Key::F(5))`, `Shortcut::ctrl('s')`, `Shortcut::command('s')` (`menu.rs:371-407`). `Key` has `Char(char)`, named keys, `F(u8)` (`input.rs:7-61`); `Modifiers` has `shift/ctrl/alt/logo` and `NONE/SHIFT/CTRL/ALT` (`input.rs:63-98`). `Shortcut::ctrl(',')` therefore works for Ctrl+,.
- `Ui::set_menu(form, Option<Menu>)`, `Ui::menu_mut(form)` (in-place, silent) (`menu.rs:821-839`); `Ui::popup_menu(form, menu, point)` opens a context menu at a **form-client** point (`menu.rs:672-680`); `Ui::set_form_context_menu` installs a handler on an existing form (`app.rs:1073-1078`); `Ui::set_widget_context_menu` replaces/clears a widget's built-in context menu (`app.rs:1080-1092`). `FormBuilder::menu`/`.on_context_menu` set the initial ones (`app.rs:3484-3490, 3509-3513`).
- **Shortcuts** match only the form's **menu bar** items, only enabled `Action::Message` items; disabled items/submenus are skipped (`menu.rs:185-199, 1217-1235`). Put an accelerator on a menu item, or use `FormBuilder::on_key` (runs after controls and menu shortcuts decline; `app.rs:3492-3498`). `&` is a mnemonic; `ui.set_keyboard_cues(KeyboardCues::{WhenUsed, Always})` chooses when underlines/focus rects show (`app.rs:1021-1025`). Menu icons: `ui.set_menu_images(images: ImageList)` + `MenuItem::image(index)` (`app.rs:1094-1108`; `menu.rs:290-301`). `Ui::set_command_bar_style(CommandBarStyle::Flat)` gives flat 2001–2002 bars; default `Native` (`app.rs:1044-1071`).

```rust
let menu = Menu::new().submenu("&File", Menu::new()
    .item(MenuItem::new("&New").shortcut(Shortcut::ctrl('n')).on_click(Msg::New))
    .item(MenuItem::new("&Open...").shortcut(Shortcut::ctrl('o')).on_click(Msg::Open))
    .separator().item(MenuItem::new("E&xit").on_click(Msg::Exit)));
let mut form = ui.form().caption("EO Studio").size(900, 640).menu(menu)
    .on_context_menu(Msg::ContextMenu).on_close(Msg::Exit);
```

- **Toolbar**: `ToolBar::new()` is auto-sized, `Align::Top` (`toolbar.rs:300-342`). `.images(ImageList)`, `.button(ToolButton)`, `.flat(bool)`, `.button_faces(bool)`, `.show_captions(bool)`, `.list(bool)`, `.button_size(w,h)` (`toolbar.rs:494-539`). `ToolButton::new/check/drop_down(caption, Menu)/separator/divider`; `.image(index)`, `.enabled(bool)`, `.down(bool)`, `.grouped(bool)`, `.allow_all_up(bool)`, `.visible(bool)`, `.hint(str)`, `.on_click(|| Msg)` (`toolbar.rs:135-225`). `.band(id, title)` joins the 2002 `ToolBand` host, persisted with `Ui::tool_band_layout`/`apply_tool_band_layout`/`save_tool_band_layout`/`reset_tool_band_layout` (`toolbar.rs:345-347`; `app.rs:1420-1474`). Runtime enabling: `ui[toolbar].set_button_enabled(index, bool)`, `set_down`, `set_button_visible`, `is_down`, `is_button_enabled` (`toolbar.rs:459-577`). There is no `set_images` on `ToolBar`; `.images` is builder-only (`toolbar.rs:502-505`).
- **StatusBar**: `StatusBar::new()` is `Align::Bottom`, 20 px (`statusbar.rs:139-152`); panels are `StatusPanel::new(text).spring()/.width(n)/.auto_width()/.alignment(..)` (`statusbar.rs:57-107`). Update with `ui[status].set_text(panel_index, text)`; read with `.text(index) -> Option<&str>` (`statusbar.rs:173-223`). Indices are 0-based in creation order.
- **Command enabling**: no central command/action registry. Compute a `Vec<bool>`/flags and write into menu items and toolbar buttons (datadesk `examples/datadesk/src/main.rs:1168-1190`; workbench `examples/workbench/src/main.rs:4380-4445`):

```rust
{ // scoped: menu_mut borrow ends before other Ui access
    let Some(file) = ui.menu_mut(self.form).and_then(|m| m.items_mut().first_mut().submenu_mut()) else { return };
    file.items_mut()[1].set_enabled(self.has_selection);
    file.items_mut()[3].set_checked(self.show_toolbar);
}
for (i, enabled) in self.nav_enabled.iter().enumerate() { ui[self.toolbar].set_button_enabled(i, *enabled); }
```

## 4. Docking

`DockHost<M>` is a container defaulting to `Align::Client` (`dock.rs:940-990`). Build it with `.sizes(DockSizes { left, right, top, bottom })`, `.dirty_marker(DirtyMarker::{None, Star})`, `.tab_close_buttons(bool)`, `.middle_click_closes(bool)`, `.active_files_menu(bool)`, and `.on_close(Fn(&str)->M)`, `.on_activate(Fn(&str)->M)`, `.on_state_changed(Fn(&str, DockPanelState)->M)`, `.on_layout_changed(Fn()->M)`, `.on_document_order_changed(Fn(&[&str])->M)` (`dock.rs:993-1054, 1106-1109`). `DockPanel::new(title)` is a tool window; `.id(stable_id)`, `.closable`, `.pinnable`, `.document`, `.dirty` (`dock.rs:199-262`). `DockSide::{Left,Right,Top,Bottom,Centre,Tabbed,Float}` (`dock.rs:30-49`).

Add panes with `Ui` methods returning `(Handle<DockPanel>, Handle<W>)`; the content is automatically `Align::Client` inside the panel (`app.rs:1198-1254`):

```rust
let dock = form.add(DockHost::new().dirty_marker(DirtyMarker::Star).active_files_menu(true)
    .on_close(|id| Msg::ClosePanel(id.to_owned()))
    .on_activate(|id| Msg::ActivatePanel(id.to_owned()))
    .on_layout_changed(|| Msg::LayoutChanged));
let (project_panel, project_tree) = form.ui().dock_tool(dock,
    DockPanel::new("Project").id("project"), DockSide::Left, TreeView::new());
let (props_panel, props_body) = form.ui().dock_tool(dock,
    DockPanel::new("Properties").id("properties"), DockSide::Right, Panel::new().bevel_outer(Bevel::None));
let props = form.add_to(props_body, PropertyGrid::new().align(Align::Client));
form.ui().dock_new_group(props_panel, DockSide::Right); // second group below the first
let (doc_panel, editor) = form.ui().dock_document(dock,
    DockPanel::new("aeven.toml").id("map:aeven"), Memo::new(""));
```

- **Dirty asterisk is present**: `DirtyMarker::Star` appends `" *"` (`dock.rs:86-95, 1096-1103`). Use `ui.set_panel_dirty(panel, dirty)` — it updates both panel widget and host entry silently (`app.rs:1367-1388`); `DockPanel::set_dirty` alone updates only the widget.
- Silent programmatic operations: `dock_new_group(panel, side)` (`app.rs:1256-1272`), `dock_to(panel, target, side)` (`app.rs:1274-1302`), `close_panel(panel)` (`app.rs:1304-1321`), `show_panel(panel)` (`app.rs:1341-1352`), `activate_panel(panel)` (`app.rs:1354-1365`), `float(panel, rect)` / `redock(panel)` (`app.rs:1760-1779`). Host queries: `panel_side`, `panel_state`, `is_panel_closed`, `is_panel_active`, `active_panel_id`, `active_document_id`, `document_order`, `is_panel_dirty`, `tab_rect`, `close_rect`, `pin_rect`, `auto_hide_rect`, `floating_rect` (`dock.rs:1563-1855`).
- **Persistence**: `DockLayout` is serde RON (`dock.rs:832-843`) with `save() -> String` and `load(&str) -> Result<Self, String>` (note `String`, not `bevel::Error`; `dock.rs:845-855`). Wrappers: `ui.dock_layout(host) -> Option<DockLayout>`, `ui.apply_dock_layout(host, &layout)` (silent; `Ui` returns `()` while `DockHost::apply_layout` returns `bool`), `ui.save_dock_layout(host) -> Option<String>`, `ui.reset_dock_layout(host)` (`app.rs:1390-1417`). Unknown panel ids are ignored; panels not named by the layout are closed; phase-1 RON loads with defaulted `group`/`floating`/`auto_hidden` (`dock.rs:761-800, 1262-1320`).

```rust
if let Some(text) = ui.save_dock_layout(self.dock) { let _ = std::fs::write(layout_path, text); }
if let Ok(text) = std::fs::read_to_string(layout_path)
    && let Ok(layout) = DockLayout::load(&text) { ui.apply_dock_layout(self.dock, &layout); }
```

- **Phase 1 vs phase 2**: both are implemented in current source. `docs/milestones/M5.md:12-15, 124-157` records phase 2 as done, even though bevel `DESIGN.md` §17 still calls it future work (stale doc; trust M5 + source). Phase 1: in-window host with left/right/top/bottom zones, multiple groups with splitters, bottom tool tabs and top document tabs, drag captions/tabs with guides, tool captions (title/close/pin), RON layout persistence (`DESIGN.md:259-267`). Phase 2 (now present): floating panels as native tool windows on desktop / virtual on WASM, tests and `BEVEL_VIRTUAL_WINDOWS=1`; auto-hide pin collapse with edge strips and hover flyouts; `DockPanelState::{Docked, Floating, AutoHidden}` + `on_state_changed`; floating/auto_hidden layout fields; F6/Shift+F6 pane cycling, Ctrl+F6/Ctrl+Tab document cycling, Ctrl+F4 close; document tab drag reorder with `on_document_order_changed`; `DirtyMarker`; optional per-tab close glyphs; middle-click close; Active Files drop-down (`docs/milestones/M5.md:124-157`; `dock.rs:65-95, 1005-1054`; `app.rs:1760-1779`). Wayland cannot report window positions, so floating panes open where the compositor decides, positions are not restored, and guaranteed re-dock gestures are dragging a pane tab inside the client or double-clicking the floating title bar (`docs/milestones/M5.md:136-150`; `DESIGN.md` §5.4).
- **Gotchas**: A user close already marks the panel closed before emitting `on_close(panel_id)` and `on_layout_changed` (`dock.rs:2975-2983`); do not call `close_panel` again in response. The message carries the **string id**, not a handle; keep an id → `Handle<DockPanel>` map for documents/panes you need to activate, retitle or reopen. **Closing keeps widgets alive**: `close_panel` hides and `show_panel` restores the same widgets (`dock.rs:1499-1536`; test comment `crates/bevel/tests/dock.rs:375-389`), and there is no destroy/remove-panel API (gap 10). **`DockPanel::set_title` does not update the host's caption/tab**: title/id/dirty/closable/pinnable are copied into a `PanelSpec` at insert (`app.rs:1228-1251`; `dock.rs:1111-1157`), and host tabs/captions paint `entry.title` (`dock.rs:1096-1103, 2626-2681`); there is no `Ui::set_panel_title` (gap 10). `on_layout_changed` fires only for user actions, not programmatic setters (`dock.rs:1014-1019`); persist there and at exit. `on_document_order_changed` passes `&[&str]`; copy the strings before returning. For an inner layout (header + tree) pass a `Panel::new().bevel_outer(Bevel::None)` as the dock content and add children to the returned content handle (workbench `examples/workbench/src/main.rs:6544-6600`).

## 5. TreeView

`TreeView<M>` is a hierarchical tree with images, single selection, lazy children and optional in-place label editing (`tree_view.rs:163-205`). `TreeNode` carries caption, app `key`, `image`, `selected_image`, `has_children`, `bold`, `dimmed` (`tree_view.rs:65-123`). `NodeId` is stable until the node is removed (`tree_view.rs:30-33`).

```rust
let tree = form.add(TreeView::new().images(icons.clone())
    .show_lines(true).show_buttons(true).bounds(0, 0, 240, 0)
    .on_change(Msg::TreeSelect)   // Fn(Option<NodeId>) -> M
    .on_expand(Msg::TreeExpand)   // Fn(NodeId) -> M
    .on_activate(Msg::TreeOpen)); // double-click or Enter, Fn(NodeId) -> M
let root = ui[tree].add_root(TreeNode::new("Items").key("table:items").image(icon::FOLDER).has_children(true));
// On TreeExpand(node): ui[tree].set_children(node, children); (once)
ui[tree].set_children(root, items.iter().map(|it| TreeNode::new(&it.name).key(&it.key).image(icon::ITEM)));
ui[tree].expand(root); // silent; does not emit on_expand
```

- Builders: `.root(TreeNode)`, `.images(ImageList)`, `.show_lines(bool)`, `.show_buttons(bool)`, `.show_root(bool)`, `.hide_selection(bool)`, `.on_change(Fn(Option<NodeId>)->M)`, `.on_activate(Fn(NodeId)->M)`, `.on_expand(Fn(NodeId)->M)`, `.on_collapse(Fn(NodeId)->M)`, `.editable_labels(bool)`, `.on_label_edit(Fn(NodeId,String)->M)`, `.on_drop(Fn(&DragData,NodeId,DropPosition)->Option<M>)`, `.draggable(bool)` (`tree_view.rs:267-367`).
- Runtime: `add_root`, `add_child`, `set_children`, `remove`, `clear`; `roots`, `children`, `parent`, `caption`, `set_caption`, `key`, `set_image`, `set_selected_image`, `find(key)`; `is_expanded`, `expand`, `collapse`, `selection`, `select(Option<NodeId>)`, `visible_nodes`, `top_row`; `hit_test(point, font, metrics) -> Option<NodeId>`; `begin_edit`/`editing`/`cancel_edit`; `set_bold`/`set_dimmed` (`tree_view.rs:369-643`). `select(Some(node))` expands ancestors and scrolls silently (`tree_view.rs:619-633`).
- **Lazy children**: `TreeNode::has_children(true)` shows `+` until children exist; expanding emits `on_expand`; the app calls `set_children` (`tree_view.rs:105-110, 318-324, 473-492`). The tree never requests children itself.
- **Context menus**: `TreeView` has no `on_context` callback. Use `form.on_context_menu(Msg::ContextMenu)` for a form-client `Point`, convert to widget coordinates, call `ui[tree].hit_test(point, ui.font(), ui.theme_metrics())` (`tree_view.rs:426-442`; `Ui::font` `app.rs:985-988`; `theme_metrics` `app.rs:961-965`), then `ui.popup_menu(form, menu, point)`. Note `Ui::widget_rect` is outer-window-relative while `Msg::ContextMenu` is client-relative: subtract the frame/menu client origin (`Ui::form_client_origin - Ui::form_rect.origin`; `app.rs:1806-1863`). `ui.set_widget_context_menu(tree, Some(menu))` exists for a static menu acting on the current selection (`app.rs:1080-1092`) but does not identify the clicked node and the widget's own context hook is sealed (`widget.rs:1254-1261`).
- **Selection/double-click**: `on_change(Option<NodeId>)` on selection change; `on_activate(NodeId)` on double-click/Enter (without it double-click toggles expand) (`tree_view.rs:304-316`). There is no right-click selection event: only left-button pointer events reach widgets other than Canvas/Viewport (`widget.rs:460-461`).
- **Filtering**: no built-in filter or node visibility flag. Rebuild app-side: save `selection().and_then(|n| key(n))`, `clear()`, add matching roots/children, expand what should be open, restore with `find(key)` + `select` (workbench `examples/workbench/src/main.rs:2476-2510`; Explorer lazy loading `examples/explorer/src/main.rs:950-960`). A rebuild loses expansion/scroll state unless you save and reapply it.
- **Performance (~2000 nodes)**: each node is an owned `TreeNode`/`String` in a `SlotMap` (`tree_view.rs:125-141, 165-168`); painting is already row-virtualised (skips to `top_row`, takes `visible` rows; `tree_view.rs:948-970`). But `add_root`, `add_child`, `set_children`, `remove`, `clear`, `expand`, `collapse` and `select` call `rebuild()`, which walks the visible tree into `rows` (`tree_view.rs:444-517, 645-681`). Adding 2000 nodes one-by-one with `add_child` triggers ~2000 rebuilds; build a collapsed root first and add children in one `set_children(node, children)` batch (one rebuild per batch). 2000 nodes are otherwise fine in memory. `find(key)` is a linear scan over all nodes (`tree_view.rs:584-590`); cache `NodeId`s by key when O(1) lookup matters. There is no external row-source model (gap 8).

## 6. ListView and Grid

### ListView

`ListItem::new(caption)`, `.image(index)`, `.subitem(text)`, `.subitem_image(column, index)` (column ≥ 1), `.bold(bool)`; `.caption()`, `.text(column)` (`list_view.rs:62-130`). Columns are `Column::new(caption).width(..).alignment(..)` (`examples/explorer/src/main.rs:541-556`). `ListViewStyle::{Report, LargeIcon, SmallIcon, List}` (`list_view.rs:48-60`).

```rust
let list = form.add(ListView::new().style(ListViewStyle::Report).images(small_icons.clone())
    .column(Column::new("Name").width(180)).column(Column::new("Type").width(120))
    .multi_select(true).row_select(true)
    .on_change(Msg::ListSelect)      // Fn(Option<usize>) -> M
    .on_activate(Msg::ListOpen)      // Fn(usize) -> M
    .on_column_click(Msg::ListSort)); // Fn(usize) -> M
ui[list].set_items([ListItem::new("wooden_sword").image(0).subitem("item")]);
// Large data: only shown/searched rows call the closure.
ui[list].set_virtual_rows(rows.len(), move |row| ListItem::new(&rows[row].name).image(rows[row].icon));
ui[list].set_count(new_len); // virtual count changed
```

- Builders/methods: `.column`, `.items`, `.virtual_rows(count, Fn(usize)->ListItem)`, `.images`, `.small_images`, `.style`, `.row_select`, `.hide_selection`, `.show_header`, `.multi_select`, `.on_change`, `.on_activate`, `.on_column_click`, `.draggable`; runtime `set_items`, `set_virtual_rows`, `set_count`, `set_style`, `set_small_images`, `set_column_width`, `set_column_caption`, `set_sort_indicator`, `selection`, `selected_rows`, `set_row_selected`, `select`, `item(row)`, `len`, `columns`, `top_row` (`list_view.rs:262-635`). Groups: `ListGroup::new(title).items(n)`, `.set_groups` (`list_view.rs:132-169, 318-344`).
- Virtual mode stores `count` + callback (`list_view.rs:178-203`); only visible/searched rows call it and selection is preserved by row index where possible (`list_view.rs:346-369, 493-527`). Explorer tests 100,000 rows (`examples/explorer/src/tests.rs:98-110`).
- **No in-place editing**, no editable cells/row add/remove. **No public `hit_test`** (private `item_at`, `list_view.rs:860-895`), no right-click row event; only form `on_context_menu` plus `selection()`/`on_change`. **No `set_images` for the main (`LargeIcon`) list** — only the `images` builder and `set_small_images` (`list_view.rs:371-387`); `ImageList` is fixed-size and immutable (`image/mod.rs:244-307`). For a graphics thumbnail grid, build the `ImageList` up front or recreate the widget/tab (gap 14).
- Dragging: `.draggable(true)` produces a `ListViewDrag { rows, text }` payload (`list_view.rs:461-472, 1645-1659`; `dnd.rs:167-174`), accepted by `TreeView::on_drop` (`examples/explorer/src/main.rs:535-539`). `ListView` does not accept OS file drops (gap 13). `sort_indicator` only draws the arrow; sorting is app-side (`list_view.rs:563-573`).

### Grid

`Grid<M>` is a string grid with fixed header/indicator, virtual cells and inline editing (`grid.rs:217-268`). `GridColumn::new(caption)` with `.width`, `.alignment`, `.edit(GridEdit)`, `.read_only()`, `.check()`, `.combo(Vec<String>)` (`grid.rs:70-150`). `GridEdit` is only `Text`, `None`, `Check`, `Combo(Vec<String>)` (`grid.rs:55-68`). Cells are `Vec<Vec<String>>` or `Cells::Virtual { rows, cell: Fn(usize,usize)->String }` (`grid.rs:153-180`).

```rust
let grid = form.add(Grid::new().row_select(true)
    .column(GridColumn::new("Name").width(180))
    .column(GridColumn::new("Rate").width(70).alignment(Alignment::Right))
    .column(GridColumn::new("Active").width(60).check())
    .on_select(Msg::CellSelected)    // Fn(row, col) -> M
    .on_edit(Msg::CellEdited)        // Fn(row, col, String) -> M
    .on_activate(Msg::CellActivated) // double-click Fn(row, col) -> M
    .on_header_click(Msg::SortBy));  // Fn(col) -> M
ui[grid].set_columns([GridColumn::new("Name").width(180), GridColumn::new("On").check()]);
ui[grid].set_cells([vec!["wooden_sword".into(), "True".into()]]);
ui[grid].insert_cells(0); ui[grid].remove_cells(0); ui[grid].set_insert_row(Some(0));
ui[grid].select(Some((0, 0))); // silent
ui[grid].set_virtual_cells(rows.len(), move |r, c| self.cell_text(r, c)); // visible cells only
```

- Builders: `.column`, `.header(bool)`, `.indicator(bool)`, `.indicator_width(i32)`, `.row_height(i32)`, `.row_select(bool)`, `.hide_selection(bool)`, `.row_resize(bool)`, `.on_select`, `.on_edit`, `.on_activate`, `.on_expander`, `.on_header_click`, `.on_column_resized`, `.virtual_cells`. Runtime: `set_columns`, `set_cells`, `set_virtual_cells`, `set_text` (owned only), `insert_cells`/`remove_cells` (owned only), `set_insert_row`, `set_row_details(GridRowDetail { indent, expander })`, `set_row_height`/`get_row_height`, `set_column_width`/`set_column_caption`, `select`, `caret`, `selection`, `rows`, `cols`, `cell`, `sort_indicator` (`grid.rs:354-637`).
- Editing: `F2`, Enter or typing starts an embedded `Edit` for `Text`/`Combo`; Enter commits, Esc cancels; `Check` toggles on Space/Enter/double-click; combo choices open a popup menu of `MenuItem::command` (`grid.rs:55-68, 888-985, 1597-1818`). Check cells parse `"true"|"yes"|"y"|"1"|"on"|"checked"` as true (`parse_check`, `grid.rs:1000-1005`) and write localized `True`/`False` (`grid.rs:883-897`). `on_edit(row,col,text)` gets the committed text; **a virtual grid never writes the value back** — the app must update its source in `on_edit` and repaint.
- Selection: focused cell + Shift range; `row_select(true)` highlights whole rows and shows DB indicators (`▶` current, `I` editing, `*` insert; `grid.rs:217-268, 1881`). `on_select(row,col)` fires only for user moves; `select` is silent (`grid.rs:842-877`). `on_activate(row,col)` fires on double-click after moving the caret and starting an editor (`grid.rs:437-443`).
- **No cell images / no custom editors**: cells are strings only (`grid.rs:153-180`), `GridEdit` is closed. Workaround for an item picker: react to `on_activate` and open an app modal/modeless picker form, or use an ellipsis row in PropertyGrid.
- `GridRowDetail` gives tree-style indentation/expanders in column 0; expander clicks emit `on_expander(row)` (`grid.rs:193-203, 451-466`). Users can drag row heights unless `.row_resize(false)`. Header clicks/sort are app-driven; `set_sort_indicator(Some((col, ascending)))` is visual only (`grid.rs:456-466, 621-637`). No public `hit_test` or cell context-menu event either.

## 7. PropertyGrid

`PropertyGrid<M>` is the two-column name/value inspector (`property_grid.rs:504-541`). `PropertyRow` constructors: `text`, `integer(name, value, min, max)`, `bool`, `choice(name, options, selected)`, `color`, `set`, `ellipsis`, `read_only`, `category(name, rows)` (`property_grid.rs:253-317`). Modifiers: `.description`, `.category_of`, `.default_value(Value)` (different → bold name), `.image(Image)` (16×16 before value), `.spin()` (integer up-down), `.dialog()` (colour ellipsis), `.id(PropertyId)`, `.child`, `.children`, `.expanded` (`property_grid.rs:319-404`). `Value` is `Text(String) | Integer(i32) | Bool(bool) | Enum(usize) | Color(Color) | Set(Vec<String>)` (`property_grid.rs:109-174`); `PropertyKind` is `Text | Integer {min,max} | Bool | Enum(Vec<String>) | Color | Set | Ellipsis | Category | ReadOnly` (`property_grid.rs:176-204`).

```rust
let props = form.add(PropertyGrid::new().name("Properties").description(true)
    .sort(PropertySort::Category).align(Align::Client)
    .on_change(Msg::PropertyChanged)   // Fn(PropertyId, Value) -> M
    .on_select(Msg::PropertySelected)  // Fn(PropertyId) -> M
    .on_activate(Msg::PropertyActivated)); // Fn(PropertyId) -> M
ui[props].set_rows([PropertyRow::category("Identity", [
    PropertyRow::read_only("Key", "wooden_sword").id(1),
    PropertyRow::text("Name", "Wooden Sword").id(2),
    PropertyRow::integer("Graphic", 12, 0, 4096).spin().id(3),
    PropertyRow::choice("Type", ["Weapon", "Armor", "Other"], 0).id(5),
    PropertyRow::ellipsis("Drops", "3 entries").id(7),
])]);
```

- `set_rows` is silent and keeps expansion/selection for surviving ids; `set_value(id, value)`, `select(id)`, `expand(id, bool)`, `set_sort`, `set_name_width`, `set_description_visible` are silent (`property_grid.rs:661-815`). `PropertyId` defaults to depth-first position; set explicit stable `.id(..)` when row order changes (`property_grid.rs:80-101, 648-682`).
- `PropertySort::{None, Name, Category}`; `Category` groups by `.category_of(..)`, `PropertyRow::category(..)` creates a span-both-columns expandable band (`property_grid.rs:67-78, 310-317, 789-815`).
- Editing: Text/Integer inline `Edit` (integer digits-only, clamped on commit); Bool drop-down / double-click toggles; Enum string drop-down / double-click cycles; Color 16-colour drop-down (+ optional ellipsis dialog); Set is display-only `[a,b]`; Ellipsis has a `…` button; Category/children expand (`property_grid.rs:1-16, 109-204, 1368-1460`). Drop-downs are bevel-internal `DropList`s of strings (`property_grid.rs:497-502, 1260-1330`).
- Events: `on_change(id, Value)` on committed user changes; `on_select(id)` on selection change; `on_activate(id)` on an ellipsis button, double-click on an ellipsis/colour-dialog row, or Ctrl+Enter on a row with `has_dialog()` (Ellipsis or Color with `.dialog()`) (`property_grid.rs:842-858, 1368-1460, 2220-2310, 2503-2511`). The app opens its own dialog on activate and writes back with `set_value(id, Value::Text(..))` — the supported custom-editor pattern today.
- **No custom editor hook**: `PropertyKind` has no `Custom` variant or callback; choices are plain strings with no per-option images/flags; drop-downs are not searchable. An item/NPC/map reference row can only use an ellipsis row + app modal picker until bevel adds an editor hook/RefField (gap 5).

## 8. Combo/drop-downs and popups

`ComboBox<M>`: `ComboStyle::DropDown` (editable) or `DropDownList` (`combo.rs:25-33`). API: `.style`, `.items(Strings)`, `.drop_down_count(rows)`, `.selected(row)`, `.on_change(Fn(Option<usize>)->M)`, `.on_text(Fn(String)->M)`, `.set_items`, `.set_item_indents(Vec<i32>)`, `.set_leading_image(Option<Image>)`, `.len`, `.selection`, `.text`, `.set_text`, `.select(Option<usize>)`, `.is_dropped_down` (`combo.rs:113-217`). The open list is an internal text-row popup as wide as the box, up to `drop_down_count` (8) rows, scrollable, keyboard/type-selectable (`combo.rs:240-340, 631-682`).

**Searchable reference picker (DESIGN §6.2) is not possible as a true popup today**:
- Per-item images are impossible in `ComboBox`: rows are strings (`combo.rs:119-159, 360-400`); `set_leading_image` only draws one image left of the **closed field** (`combo.rs:161-170`). No icon/id columns, no item struct.
- No public popup host for arbitrary widgets: `mod popup` is private (`lib.rs:315`), the popup stack is `pub(crate)` (`popup.rs:121-145`; `EventCx::open_popup`/`paint_popup`/`popup_pointer` `widget.rs:561-618, 1239-1250`), and custom widgets cannot implement the sealed trait (`widget.rs:900-901`). Public popup-style APIs are only **menus** (`Menu`/`MenuItem` with optional icons via `ui.set_menu_images`, checkmarks and shortcuts; `menu.rs:32-363`), `MessageBox`, and common dialogs. A `Menu` cannot host a filter `Edit` or multi-column icon rows.
- Options for EO Studio: (1) app-side workaround — a modal/modeless `BorderStyle::Dialog`/`ToolWindow` form with an `Edit` filter, a report `ListView` (icon/name/id columns) and OK/Cancel; it is a separate window, not a drop-down, but usable immediately for RefField and “Go to anything”; (2) crude inline `ComboBox::DropDown` with `.on_text` calling `set_items` to filter names — no icons/id columns and filtered-row reindexing; (3) correct bevel change (gaps 1/2) — add a reusable popup-list widget (icons + columns + filter `Edit`) using the existing internal popup stack (`popup.rs:36-61`; `widget.rs:1239-1250`), or extend ComboBox with item images/filtering. That popup stack already supports owner-painted popups with pointer/keyboard routing, so this is a widget/API addition, not new platform work.

## 9. Edit, spin/numeric, check box, labels with images, GroupBox/Panel/ScrollBox

- **Edit**: `Edit::new(text)`, `.max_length`, `.read_only`, `.drag_and_drop`, `.password`, `.on_change(Fn(String)->M)`; runtime `.text`, `.set_text`, `.set_read_only`, `.selected_text`, `.select`, `.select_all`, `.can_undo`, `.preedit_text` (`edit.rs:460-585`). Auto-height follows font (121×21 default) (`edit.rs:460-473`). No placeholder/cue banner, validation styling, or date mask. `on_change` fires for user edits only.
- **SpinEdit**: `SpinEdit::new()` (121×21, range 0..=100), `.range(min,max)`, `.value(i32)`, `.step(i32)`, `.page(i32)`, `.on_change(Fn(i32)->M)`; runtime `.get_value()` (older naming), `.min`, `.max`, `.set_range`, `.set_value` (`spin.rs:73-160`). Arrows/Up/Down clamp; typed text parses on commit; setters silent (`spin.rs:40-45`).
- **CheckBox/RadioButton**: `CheckBox::new(caption)`, `.checked`, `.state(CheckState)`, `.allow_grayed`, `.on_change(Fn(bool)->M)`, `.on_state(Fn(CheckState)->M)`; runtime `.is_checked`, `.check_state`, `.set_checked`, `.set_state` (`check.rs:20-33, 132-218`). `CheckState::{Unchecked, Checked, Grayed}`; `on_change` treats Grayed as false — use `on_state`. `RadioButton::new(caption).checked(bool).on_select(M)` (`check.rs:349-405`); radios auto-group with siblings in the same parent, `.start_group(true)` begins a new arrow-key group (`docs/book/src/keyboard.md`).
- **Labels with images**: `Label` has **no image API**, only `caption`, `alignment`, `word_wrap`, `show_accel_char` (`label.rs:26-126`). Place an `ImageView` next to a `Label` in a `Panel` (`image_view.rs:13-120`). `ImageView::new(Image)`, `.empty()`, `.center(bool)`, `.stretch(bool)`, `.proportional(bool)`, `.image()`, `.set_image(Option<Image>)`; it has no click/event callback. Clickable image buttons/hyperlink labels are gaps 3/4.
- **Containers**: `GroupBox::new(caption)` places children below caption inside the etched frame (`container.rs:19-116`). `Panel::new()` defaults to raised outer bevel; `.bevel_outer(Bevel::None)` removes it; `.bevel_inner`, `.bevel_width`, `.border_width`, `.caption` (`container.rs:199-305`). `ScrollBox::new()` has a sunken border and automatic vertical/horizontal bars; children use client coordinates inside the 2 px border, and content extent is computed from child rectangles (`scroll_box.rs:21-123, 157-211`). `.fill_viewport(true)` keeps `Align::None` children at least viewport-sized; `.position() -> Point`, `.scroll_to(Point)` (`scroll_box.rs:64-86`). Wheel scrolls 8 px/line. There is no flow/label-column container (gap 15).

```rust
let scroll = form.add(ScrollBox::new().align(Align::Client));
let group = form.add_to(scroll, GroupBox::new("Item").bounds(8, 8, 380, 420));
form.add_to(group, Label::new("Name:").bounds(10, 22, 80, 13));
form.add_to(group, Edit::new("Wooden Sword").anchors(Anchors::LEFT | Anchors::RIGHT)
    .bounds(96, 18, 260, 21).on_change(Msg::NameChanged));
form.add_to(group, SpinEdit::new().range(0, 4096).value(12).bounds(96, 46, 90, 21)
    .on_change(Msg::GraphicChanged));
form.add_to(group, CheckBox::new("&Two handed").bounds(96, 76, 180, 17)
    .on_change(Msg::TwoHandedChanged));
```

`TrackBar` (`trackbar.rs:90-203`), `ProgressBar` (`progress.rs:59-155`), and standalone `ScrollBar` (`scrollbar.rs:33-108`) cover numeric ranges/progress.

## 10. Image and ImageList

`Image` is an immutable Arc-shared RGBA bitmap (`crates/bevel/src/image/mod.rs:19-33`). Constructors/accessors:
- `Image::from_rgba(width, height, Vec<u8>) -> Result<Self, Error>` (tight RGBA rows, top first; rejects wrong length/zero dimension) (`image/mod.rs:51-64`). `from_png(bytes)`, `from_bmp(bytes)`, `from_bytes(bytes)` (sniffs PNG/BMP) (`image/mod.rs:77-125`). `from_png` supports RGB/RGBA/grayscale/grayscale-alpha; indexed PNGs are rejected as "PNG palette not expanded" (`image/mod.rs:77-106`).
- `with_color_key(Color)` and `with_auto_color_key()` (bottom-left pixel key, VCL `tmAuto`) return a new image with those pixels transparent (`image/mod.rs:127-144`). `width()`, `height()`, `size() -> Size`, `rgba() -> &[u8]`, `pixel(x,y) -> Color` (panics out of bounds), `crop(Rect) -> Option<Image>` (`image/mod.rs:146-192`).
- `ImageList`: fixed-size strip. `ImageList::new(width, height)`, `add(&Image) -> usize` (crops or pads with transparency to the list size — no scaling), `add_strip(&Image) -> usize` (horizontal strip split by width), `len`, `is_empty`, `image_size`, `get(index) -> Option<&Image>` (`image/mod.rs:236-307`). No `set`/`remove`. `ImageList` derives `Clone` and snapshots its `Vec<Image>` (cheap Arc handles), so adding to the app's list after passing it to a widget does not update the widget (`image/mod.rs:239-242`).
- Using: `TreeView::images`/`TreeNode::image`; `ListView::images`/`small_images`/`ListItem::image`/`subitem_image`; `ToolBar::images`/`ToolButton::image`; `MenuItem::image` via `Ui::set_menu_images`; `PropertyRow::image` (single 16×16 value image, no list index). `Button` has no image method.

```rust
let pixels: Vec<u8> = (0..16 * 16).flat_map(|_| [255u8, 0, 0, 255]).collect();
let icon = Image::from_rgba(16, 16, pixels)?;
let mut icons = ImageList::new(16, 16);
let idx = icons.add(&icon);
let tree = form.add(TreeView::new().images(icons.clone()));
let root = ui[tree].add_root(TreeNode::new("Item").image(idx));
let png = Image::from_png(&png_bytes)?;
let bmp = Image::from_bmp(&bmp_bytes)?;
```

Memory/perf: `Image` clones cheaply; decoded RGBA stays alive in `ImageData.rgba` (no lazy decode/eviction). On first draw pixels are copied into the single **1024×1024 CPU/GPU atlas** shared with glyphs (`render/atlas.rs:3-18`; `text/mod.rs:144-153, 189-223`). Images larger than half the atlas (512 px on either side) are nearest-neighbour downscaled (`text/mod.rs:152-153, 189-217`). The atlas has no per-image LRU; if full, the platform clears the glyph cache and starts over, repainting the frame (`platform/mod.rs:2810-2832`). Drawing thousands of unique large EGF bitmaps will thrash the atlas and retain RGBA buffers; a graphics browser needs app-side lazy decode/LRU or a bevel atlas eviction/per-image texture feature (gap 14). Make `ImageList`s the exact thumbnail size needed (32×32 for `LargeIcon`, 16×16 for report/small icon; `ListView::images` vs `small_images`, `list_view.rs:700-714`).

## 11. Canvas and Viewport

**Canvas** (`Canvas<M>`): `Canvas::draw(|d| ...)` replaces the recorded drawing and repaints, `draw_more` appends, `clear` empties (`canvas.rs:348-436`). `Drawing` methods (chainable, logical pixels from top-left): `fill_rect`, `frame_rect`, `rectangle`, `line`, `pixel`, `text`, `bold_text`, `text_with(at, text, color, font, size, bold)`, `image(at, &Image)`, `image_stretched(dest, &Image)`, `image_part(dest, &Image, source)`, `edge(Rect, EdgeStyle)`, `push_clip`, `pop_clip` (`canvas.rs:68-182`); `EdgeStyle::{Raised, Sunken, Etched, RaisedThin, SunkenThin}` (`canvas.rs:19-33`).

```rust
let gauge = form.add(Canvas::new().color(Color::rgb(0xffffff)).bounds(8, 8, 220, 120)
    .on_mouse(Msg::Mouse).on_key(Msg::Key).on_resize(Msg::Resized));
ui[gauge].draw(|d| {
    d.fill_rect(Rect::new(0, 0, 200, 80), Color::rgb(0xf0f0f0))
     .frame_rect(Rect::new(0, 0, 200, 80), Color::rgb(0x808080))
     .line(Point::new(5, 75), Point::new(195, 5), Color::rgb(0x000080))
     .text(Point::new(8, 8), "Load", Color::rgb(0x000000));
});
```

Input is `MouseEvent { kind: MouseKind, position: Point, buttons: MouseButtons, modifiers: Modifiers, clicks: u8 }` (`input.rs:274-288`); `MouseKind::{Down(MouseButton), Up(MouseButton), Move, Enter, Leave, Wheel(i32), HorizontalWheel(i32)}` (`input.rs:251-272`). Canvas/Viewport are the only widgets receiving right/middle button events (`widget.rs:460-461`; `Canvas::wants_all_buttons` `canvas.rs:466-468`). `on_mouse`/`on_key` return `Option<M>` (`None` declines); `on_resize(Size)`; `focusable(true)` enables keys; `Canvas::on_files_dropped(Fn(&[DroppedFile])->Option<M>)` makes it an OS drop target (`canvas.rs:385-415`). No public redraw API is needed: mutating via `ui[canvas]` invalidates layout/repaint (`app.rs:1162-1168, 3644-3653`); `Canvas` has no built-in animation (use a timer + redraw).

**Viewport** (`Viewport<M, R>`): owns a `ViewportRenderer` and a texture sized to the widget in device pixels (`viewport.rs:72-93`). Trait (`viewport.rs:36-51`):

```rust
pub trait ViewportRenderer: 'static {
    fn render(&mut self, cx: &ViewportCx<'_>, encoder: &mut wgpu::CommandEncoder,
              target: &wgpu::TextureView);
}
```

`ViewportCx` has `device: &wgpu::Device`, `queue: &wgpu::Queue`, `format: wgpu::TextureFormat`, `size: (u32,u32)` device pixels, `scale: u32` device pixels per logical pixel (`viewport.rs:20-34`). bevel re-exports the matching wgpu as `bevel::wgpu` (`lib.rs:369-370`). `Viewport::new(renderer)`, `.focusable`, `.on_mouse`, `.on_key`, `.on_resize`, `.on_frame(Fn(Duration)->M)`, `.animate(bool)`; runtime `.renderer()`, `.renderer_mut()` (marks dirty), `.invalidate()`, `.set_animating(bool)`, `.is_animating()` (`viewport.rs:128-207`). bevel calls `render` on first show, size change, `renderer_mut` or `invalidate`; otherwise it reuses the last texture (`viewport.rs:72-83`). Animation: `.animate(true)` + `.on_frame` sends a message before each display-rate frame; stop with `set_animating(false)` (`viewport.rs:169-206`); idle costs nothing. Full pattern: `examples/mapper/src/main.rs:301-315, 407-444`, `examples/mapper/src/render.rs:232-259`; its Canvas palette/overview is `examples/mapper/src/main.rs:230-252, 640-700`. A modal coordinate picker can be a modal `BorderStyle::Dialog` form containing a `Viewport` (no special helper needed).

## 12. Memo (quest editor hooks)

`Memo<M>`: multiline editor with undo, selection, clipboard, IME, line numbers, gutter marks, custom font/size, drag/drop (on by default), word wrap on by default (`memo.rs:984-1091, 1122-1192`). API includes `.word_wrap`, `.scroll_bars(ScrollBars)`, `.read_only`, `.max_length`, `.drag_and_drop`, `.window_background`, `.line_pitch(i32)`, `.tab_stops(i32)`, `.want_tab`, `.want_return`, `.on_change(Fn(String)->M)`, `.on_scroll(Fn()->M)`, `.on_caret(Fn(usize)->M)`, `.on_key(Fn(&KeyEvent)->Option<M>)`, `.on_files_dropped` (`memo.rs:1193-1499`); `text()`, `set_text()`, `lines()`, `selection()`, `select()`, `select_all()`, `caret()`, `set_caret()`, `scroll_position()`, `first_visible_line()`, `line_height()`, `visible_lines()`, `caret_rect_at(index)` (`memo.rs:1689-1885`). `ScrollBars::{None, Vertical, Horizontal, Both}` (`memo.rs:31-43`). Widget face: `.font(font).font_size(10)` (`widget.rs:395-414`; IDE at `examples/ide/src/main.rs:5867-5869`).

**Syntax colouring**: `Span::new(start, end, Color)` + `.bold()` (character offsets within one logical line) (`memo.rs:229-263`); `Highlighter = Box<dyn Fn(&str, &mut Vec<Span>) + Send + Sync>` (`memo.rs:265-268`). `.highlighter(|line, spans| ...)` installs; `set_highlighter(Option<Highlighter>)` replaces/removes; `invalidate_highlighting()` clears cache. Results are cached per logical line lazily and cleared on edits (`memo.rs:1640-1668`; `DESIGN.md` §9.3). One call per logical line; no cross-line token range. `Memo` word wrap may split one logical line across display lines.

**Code insight**: `CompletionItem::new(text, CompletionKind)` with `.detail(str)`, `.insert(str)`, `.caret(offset)`; `CompletionKind::{Method, Property, Field, Type, Keyword, Template}` (`completion.rs:24-141`). `CompletionContext { text, caret, prefix, receiver, trigger }` with `CompletionTrigger::{Dot, Explicit, Template}` (`completion.rs:143-169`). `completion_source(Fn(&CompletionContext<'_>)->Vec<CompletionItem> + Send + Sync + 'static)` and `signature_source(Fn(&SignatureContext<'_>)->Vec<Signature> + Send + Sync + 'static)` (`memo.rs:1506-1512, 1590-1596`). `Signature::new(name).parameter(..)`; `SignatureContext { text, caret, name, argument }` (`completion.rs:181-219`). The memo opens completion on Ctrl+Space, Ctrl+J, `.` or `->` (and with `.auto_completion(true)`, after typing an identifier); it filters case-insensitively by the word at the caret, navigates and commits with Enter/Tab/click, reporting accepted text through `.on_completion(Fn(String)->M)` (`memo.rs:1501-1584`; `DESIGN.md` §9.4). `signature_source` runs on `(`; the hint is a non-interactive annotation popup at the caret and cycles overloads with Up/Down (`memo.rs:1586-1602`). All setters are silent. Examples: C++ highlighter/completion/signature at `examples/ide/src/main.rs:1571-1850, 5850-5896`; short SQL highlighter `examples/datadesk/src/main.rs:1240-1285`.

```rust
fn highlighter(line: &str, spans: &mut Vec<Span>) {
    if let Some(i) = line.find("//") { spans.push(Span::new(i, line.chars().count(), Color::rgb(0x008000))); }
}
let memo = form.add(Memo::new("state main\n").word_wrap(false).scroll_bars(ScrollBars::Both)
    .line_numbers(true).highlighter(highlighter)
    .completion_style(CompletionStyle::CodeInsight)
    .completion_source(|ctx| vec![CompletionItem::new("InputNpc", CompletionKind::Method).detail("npc_behavior"))])
    .signature_source(|ctx| vec![Signature::new(ctx.name).parameter("npc_behavior behavior")])
    .on_change(Msg::QuestChanged).on_caret(Msg::Caret));
```

**Diagnostics/other hooks**: `Decoration::new((line, col_start, col_end), style)` with `.hint(text)`; `DecorationStyle::{Squiggle(Color), Underline(Color), Box(Color)}`; `.with_decorations`/`.set_decorations`/`.clear_decorations`; ranges follow same-line edits and drop if marked text is deleted (`memo.rs:300-355, 1394-1414`). `hover_hint`/`set_hover_hint(Fn(&str, usize)->Option<String>)` gives a per-character tooltip (`memo.rs:1420-1437`). Gutter: `set_mark_image(MarkId, Option<Image>)`, `set_line_mark`, `add_line_mark`, `line_marks`, `clear_line_marks`, `.mark_margin(width)`, `.line_numbers(true)`, `.on_gutter_click(Fn(usize)->M)` (`memo.rs:1268-1390`). `set_line_highlight(line, Option<(Color,Color)>)` (`memo.rs:1376-1386`). `Memo::on_key` runs after completion-popup keys and can consume keys (F12, rename).

Limits for DESIGN §6.6: spans are colour/bold only, decorations are squiggle/underline/box only, and there is **no inline image/chip widget** (gap 9). `CompletionItem` has no arbitrary image or command payload (fixed `CompletionKind` glyph); completion filters by prefix only. Context-specific text candidates work via `CompletionContext`, but an icon-bearing NPC picker or a non-insert “Pick on map…” action is not built in (use app-side `on_completion`/`on_key` conventions or change bevel).

## 13. Dialogs

- **Custom modal form**: ordinary form with `.border(BorderStyle::Dialog).modal(owner).centered().on_result(fn)`. Buttons use `.modal_result(ModalResult)` with `.default(true)`/`.cancel(true)`; Esc/close gives `close_result` (default `Cancel`, `app.rs:529`). `ModalResult::{Ok, Cancel, Abort, Retry, Ignore, Yes, No}` (`dialog.rs:18-36`). `BorderStyle::Dialog` is fixed frame; `ResizableDialog` has resize border (`frame.rs:355-370`).
- **Message box**: `ui.message_box(owner, text, caption, icon: MessageIcon, buttons: MessageButtons, on_result: impl Fn(ModalResult)->M) -> FormId` (`dialog.rs:150-163`). `MessageIcon::{None, Error, Warning, Information, Question}` (`dialog.rs:66-81`); `MessageButtons::{Ok, OkCancel, AbortRetryIgnore, YesNoCancel, YesNo, RetryCancel}` (`dialog.rs:106-148`). Sizes itself to text, centers on screen, blocks owner, returns `ModalResult` through the closure; it is asynchronous — handle the result in `update` (example `examples/explorer/src/main.rs:677-687`).
- **Open/Save file dialog**: `FileDialog::open(ui, owner, options, fs, action_msg, result_msg) -> FileDialog<M>` and `FileDialog::save(...)` (`commdlg/file.rs:267-307`). `FileDialogOptions::new()` `.title`, `.initial_dir`, `.initial_name`, `.filters([FileFilter::new("All Files (*.*)", ["*.*"])])`, `.filter_index`, `.view(FileView::{List,Details})`, `.show_hidden`, `.allow_read_only`, `.show_encoding` (`commdlg/file.rs:85-188`). The dialog is a live modal controller: reply to each `FileDialogAction` message by calling `dialog.handle(action, ui)`, keep the value until the result arrives (`commdlg/file.rs:619-717`; IDE `examples/ide/src/main.rs:4290-4325, 6120-6135`, result `4330-4380`). `FileDialogResult::{Open { path, filter, read_only }, Save { path, filter }, Cancelled}` (`commdlg/file.rs:221-242`). Filesystem is a trait: `StdFileSystem` wraps `std::fs` on desktop (`commdlg/fs.rs:389-518`), `MemoryFileSystem` for tests/browser (`commdlg/fs.rs:190+`); `FileSystem` has `places`, `list`, `exists`, `is_dir`, `create_dir`, `read` (text), `write` (text) + path helpers (`commdlg/fs.rs:123-188`). **No folder picker**: `FileDialogMode` is only `Open`/`Save` (`commdlg/file.rs:35-42`); bevel `DESIGN.md:989` says folder-browse dialogs are later. Build a custom modal form with `ListView`/`TreeView` over `FileSystem` if needed (gap 11).
- **Find/Replace**: `Ui::find_dialog(owner, FindDialogOptions, Fn(FindAction)->M) -> FindDialog<M>` and `replace_dialog` (`commdlg/find.rs:200-235`); modeless; call `dialog.handle(action, ui) -> Option<FindRequest>` from `update` and use `find_next`/`replace_all` (`commdlg/mod.rs:19-27`; example `examples/workbench/src/main.rs:7260-7285`).
- **Colour/Font**: `ui.color_dialog(owner, initial: Color, Fn(Color)->M) -> FormId` (`color_dialog.rs:931-949`); `ui.font_dialog(owner, initial: FontChoice, Fn(FontChoice)->M) -> FormId` (`font_dialog.rs:1352-1370`). Both are modal centered forms.
- **Input dialog**: none built in (not found in `Ui`, `dialog.rs`, or `commdlg`; only message box, file, find/replace, font, colour entry points). Build a small modal form with `Label`, `Edit`, OK/Cancel and `on_result` (gap 12).

```rust
let mut form = ui.form().caption("Options").size(320, 180)
    .border(BorderStyle::Dialog).modal(self.main).centered().on_result(Msg::OptionsClosed);
let body = form.add(Panel::new().align(Align::Client));
form.add_to(body, CheckBox::new("&Show hidden").bounds(12, 12, 220, 17));
form.add_to(body, Button::new("&OK").default(true).modal_result(ModalResult::Ok).bounds(150, 130, 75, 23));
form.add_to(body, Button::new("Cancel").cancel(true).modal_result(ModalResult::Cancel).bounds(230, 130, 75, 23));
```

## 14. Background work

Three APIs deliver messages to `update` in send order and none keeps the app alive after the last form closes (`app.rs:2346-2394`; book background.md):

```rust
let task: bevel::Task = ui.spawn(async { Msg::Loaded(std::fs::read("data.bin").ok()) });
task.abort(); // explicit; dropping the handle lets it keep running
let sender: bevel::Sender<Msg> = ui.sender();
std::thread::spawn(move || { let r = work(); sender.send(Msg::Loaded(r)); });
let timer: bevel::TimerId = ui.set_timer(Duration::from_millis(250), Msg::Tick);
ui.kill_timer(timer); // false if already stopped
```

- `Ui::spawn<F>(&self, future) -> Task`, `F: Future<Output=M> + MaybeSend + 'static` (`app.rs:2368-2373`); `MaybeSend` is `Send` on desktop, empty bound on WASM (`lib.rs:364`; `task.rs`). `Task::abort(&self)`, `Task::is_finished(&self) -> bool` (`task.rs:36-76`). Desktop runs futures on a thread of their own (blocking is allowed); WASM runs on the page event loop (do not block) (`DESIGN.md:122-128`).
- `Ui::sender(&self) -> Sender<M>`; `Sender<M>: Clone + Send`, `send(&self, M)` queues and wakes the event loop (`app.rs:2346-2349, 3655-3685`). Never touch widgets from another thread — send a message.
- `Ui::set_timer(interval, message)` requires `M: Clone`; intervals under 10 ms clamp to 10 ms; ticks do not pile up (`app.rs:192-193, 2375-2394`). Progress/cancel pattern (desktop thread + `Arc<AtomicBool>`, WASM timer fallback) is in `examples/mapper/src/main.rs:760-825`; long work must never run in `update`.
- Gotchas: `Msg: Clone` for timers; spawn futures must be `Send` on desktop (move owned data or convert); sender/task messages arrive in `update`, never re-entrantly.

## 15. Testing

`bevel::testing::Harness` runs an app in memory on a virtual desktop, injects real pointer/keyboard/IME/clipboard/timer input through normal hit testing, and renders frames via a GPU adapter (or wgpu software fallback) on non-WASM targets (`lib.rs:392-397`; `platform/headless.rs:1-39`). It is **not available on wasm32**.

```rust
#[cfg(not(target_arch = "wasm32"))]
use bevel::testing::Harness;
use bevel::{Key, Modifiers, Point};
#[test] fn clicking_increments() {
    let mut h = Harness::<App>::new(320, 240).expect("a GPU adapter");
    let label = h.app().label; // copy handles out; do not hold borrows across calls
    h.click(Point::new(59, 78));
    h.press_key(Key::Char('i'), Modifiers::ALT);
    assert_eq!(h.app().count, 2);
    assert_eq!(h.ui()[label].caption(), "2");
    h.assert_snapshot("counter_2"); // tests/snapshots/counter_2.png
    // h.send(Msg::Increment); h.click_widget(h.find::<Button<Msg>>("Increment").unwrap());
}
```

- Constructors: `Harness::new(width, height) -> Result<Self, Error>`, `with_scale(width, height, scale)` (`headless.rs:57-68`). Access: `app() -> &A`, `ui() -> &mut Ui<A::Message>`, `send(message)` runs `update`, `form_state` (`headless.rs:149-171`).
- Input: `pointer_move/enter/down/up`, `click`, `right_click`, `double_click`, `mouse_button`, `wheel`, `hwheel`, `drag(from,to)`, `type_text`, `press_key`, `press_key_text`, `key_down/key_up`, `hold`, `hold_shift`, `ime_preedit`, `ime_commit`, `clipboard`, `set_clipboard`, `files_dropped`, `file_dropped`, `lock_keys`, `run_timers`, `run_timers_after`, `fire_due_timers`, `wait_for_message(Duration)` (`headless.rs:174-617`). Helpers: `click_widget(handle)`, `focus_widget`, `has_focus`, `widget_rect`, `form_rect`, `form_client_rect`, `toolbar_button_rects`, `find::<W>(name)` (accessible name = caption without `&`), `widgets::<W>()`, `accessible(handle)` (`headless.rs:517-659`). `render() -> testing::Image` (`pixel`, `save_png`, `load_png`), `assert_snapshot(name)` (`headless.rs:699-817`). Menus: `menu_items()`, `menu_bar_highlight()` (`headless.rs:386-408`).
- Snapshots live at `<CARGO_MANIFEST_DIR>/tests/snapshots/<name>.png`; max 2 per channel difference; mismatch writes `<name>.new.png` and panics (`headless.rs:731-770`). Regenerate intentionally with `BEVEL_UPDATE_SNAPSHOTS=1 cargo test` and inspect PNGs before committing (`headless.rs:736`; `docs/book/src/testing.md`).
- Env vars (desktop): `BEVEL_SCREENSHOT=<dir>` renders each window's first frame offscreen and exits when all windows are captured; filename = sanitized caption + `.png` (`desktop.png` for the virtual desktop); directory is created (`platform/dev.rs:1-8, 60-121`). `BEVEL_VIRTUAL_WINDOWS=1` hosts every form as a virtual window in one OS window (`platform/mod.rs:6-8, 67-79`). `BEVEL_UPDATE_SNAPSHOTS=1` rewrites snapshots (`headless.rs:736`).
- Gotchas: `Harness::new` returns `Result`; headless snapshots need a software Vulkan adapter on Linux CI (lavapipe/llvmpipe). Do not hold `h.app()`/`h.ui()` borrows across mutable harness calls. Coordinate clicks depend on frame/menu geometry; prefer `click_widget` or `find` by accessible name. `Harness::render` returns `bevel::testing::Image` (not `bevel::Image`).

## 16. Gaps for EO Studio (DESIGN.md §6 vs bevel today)

Status: **Verified missing** = the relevant type/source API has no such member and no public alternative was found; **Partial** = a related mechanism exists; **Not found** = searched the obvious surfaces without finding one. Effort is rough: S (<1 day), M (1–3 days), L (multi-day) for a bevel change with tests.

| # | DESIGN §6 need | Status / evidence | Where in bevel | Effort |
|---|---|---|---|---|
| 1 | **RefField**: icon+name+▸ link; click opens searchable drop-down with icon/name/id columns; broken ref red + quick fix (`§6.2`) | **Verified missing.** No RefField; widget trait sealed (`widget.rs:900-901, 1268-1269`); ComboBox only string rows + one closed-field image (`combo.rs:119-170`); popup stack private (`popup.rs:121-145`). App workaround: modal form with Edit filter + ListView + Button. | `widgets/ref_field.rs` (or generalise `combo.rs` + popup-list widget) using `EventCx::open_popup`/`paint_popup`/`popup_pointer`; export in `widgets/mod.rs`, `lib.rs`; tests + theme coverage. | L |
| 2 | **Searchable quick-pick/popup list** for Ctrl+, “Go to anything”, RefField and quest argument pickers (`§6.1, §6.2, §6.6`) | **Verified missing.** Only `Ui::popup_menu` (fixed menu rows) is public (`menu.rs:672-680`); `mod popup` is private (`lib.rs:315`); no API hosts arbitrary widgets + filter `Edit` in a popup. | Same popup-list widget as #1 + `Ui::popup_*` entry point; reuse `popup.rs` stack (`PopupOwner`, `place`, paint/pointer hooks) and `ListCore` row geometry. | L |
| 3 | **Hyperlink-style label** / clickable text links (associations, warp links, used-by) and hand cursor | **Verified missing.** `Label` has only caption/alignment/word_wrap/accel (`label.rs:26-126`), no `on_click`; `Cursor` has no Hand/PointingHand (`widget.rs:810-831`). | `widgets/label.rs`: `on_click`, link style/underline, maybe image; `widget.rs` `Cursor::Hand` + platform mapping; or `LinkLabel`. | S–M |
| 4 | **Button with image / Label with image** (`§13` says Button with image; icon+text fields) | **Verified missing.** `Button` has no image field/method (`button.rs:16-120`); `Label` has no image (`label.rs:26-105`). Only ToolBar buttons, List/Tree rows and ImageView show images. | `widgets/button.rs` + `label.rs`: `Image`/`ImageList` index + alignment; paint with `PaintCx::image`; tests. | S |
| 5 | **PropertyGrid custom/searchable editors with icons** (RefField for every record field, `§6.2–§6.3`) | **Verified missing.** `PropertyKind` closed enum (`property_grid.rs:176-204`); internal `DropList` strings-only (`497-502, 1260-1330`); no custom editor callback; only one 16×16 value image (`PropertyRow::image`, `339-343`). Ellipsis opens an app dialog via `on_activate`. | `widgets/property_grid.rs`: editor-provider hook or `PropertyKind::Custom` reusing popup-list/RefField + per-option images. | M–L |
| 6 | **Grid images in cells, custom cell editors, in-place item picker** (drops/shop/talk grids, `§6.3`) | **Verified missing.** Cells are `String` only (`grid.rs:153-180`); `GridEdit` only Text/None/Check/Combo(Vec<String>) (`grid.rs:55-68`). Workaround: `on_activate` opens a picker dialog. | `widgets/grid.rs`: optional cell image/icon or `GridEdit::Custom`/editor callback + popup-list editor; preserve virtual mode. | L |
| 7 | **ListView/Grid hit-testing + row/cell context menus; row checkboxes** (graphics grid context menu, Git staging, `§6.4, §6.8`) | **Verified missing.** Public `hit_test` exists only on `TreeView` (`tree_view.rs:429-442`); List/Grid have none and widgets only get left-button events (`widget.rs:460-461`; `list_view.rs:860-895` private). No per-row checkbox in List/Tree. | `widgets/list_view.rs` / `grid.rs`: public `hit_test(point, font, metrics)`, optional row context; check state on `ListItem`/`TreeNode` or Grid `Check` column for Git. | S–M |
| 8 | **Filterable TreeView + virtual TreeView** (`§6.1` project tree; `§13` virtual children) | **Partial.** Lazy children exist (`TreeNode::has_children`, `on_expand`, `set_children`, `tree_view.rs:105-110, 318-324, 473-492`) and painting is row-virtualised (`948-970`), but no filter/visibility predicate or external row model; nodes owned in `SlotMap` (`125-141, 165-168`); every mutation rebuilds visible rows (`444-517, 645-681`); `find` linear (`584-590`). App rebuild works (workbench `2476-2510`) but loses expansion unless reapplied. | `widgets/tree_view.rs`: visibility filter/`set_filter`; bulk `add_children`/`set_roots` (S fix); optional row-source trait for >10k nodes. | M (filter/batch), L (full virtual) |
| 9 | **Inline chips/icon references in Memo; icon-bearing completions and non-insert actions** (`§4.4, §6.6`) | **Verified missing / partial.** `Span` colour+bold only (`memo.rs:229-263`); `Decoration` squiggle/underline/box (`300-355`); no inline image/chip. `CompletionItem` has no image/payload; kind glyph fixed (`completion.rs:24-141`); no command item. Completion/signature popups exist. | `widgets/memo.rs`: chip/icon span + click/hit-test; `widgets/completion.rs`: optional `Image`/custom row action or `on_pick`. | L |
| 10 | **Document tab lifecycle: retitle, destroy, API polish** (reuse map tabs, rename records, `§6.1, §6.5`) | **Partial / verified bugs.** Dirty star present (`dock.rs:86-95, 1096-1103`; `Ui::set_panel_dirty`), but `DockPanel::set_title` does not update host entries (copied at insert `app.rs:1228-1251`; host uses `entry.title` `dock.rs:1096-1103, 2626-2681`). Closing hides and keeps widgets alive (`app.rs:1304-1321`, `dock.rs:1499-1536`) with no destroy API. `DockLayout::load` is `Result<Self,String>` (`dock.rs:852-855`); `Ui::apply_dock_layout` returns `()` (`app.rs:1397-1405`) vs convention `bevel::Error`/`bool`. | `widgets/dock.rs` + `app.rs`: `Ui::set_panel_title` syncing both; `Ui::remove_panel` removing entry + children; align error/bool types. | S–M |
| 11 | **Folder picker dialog** (open/create project folder, `§6.1, §6.4`; bevel DESIGN §12 says later) | **Verified missing.** `FileDialogMode` only `Open|Save` (`commdlg/file.rs:35-42`); no folder result (`221-242`); bevel `DESIGN.md:989` marks folder dialogs later. | `commdlg/file.rs`: `FileDialogMode::Folder` + `FileDialogResult::Folder { path }` or new `FolderDialog` over `FileSystem::list/is_dir`; export. | S–M |
| 12 | **Input/prompt dialog** (new record/document name, quick rename) | **Not found.** No `Ui::input_dialog`/prompt; `dialog.rs`/`commdlg/mod.rs` expose message box/file/find/font/colour only (`lib.rs:335-346`). | `src/dialog.rs` or new `widgets/input_dialog.rs`: modal Label+Edit+OK/Cancel + typed result; reuse `FormBuilder::modal`. | S |
| 13 | **OS file drops on general widgets** (graphics editor file-manager drop, `§6.4`) | **Verified missing.** Only `Canvas`, `Memo`, `TreeView` implement `accepts_files`/`files_dropped` (`canvas.rs:546-556`; `memo.rs:3285-3295`; `tree_view.rs:1292, 1329`); ImageView/List/Grid lack it and `WidgetImpl` is sealed (`widget.rs:1195-1209`). | `ImageView`/`ListView`/`Grid`: `on_files_dropped` + `accepts_files`/`files_dropped`, or shared `Base` hook in `widget.rs`; test with `Harness::file_dropped`. | S–M |
| 14 | **Dynamic thumbnail images / lazy decode** (virtualised graphics thumbnails, `§6.4`) | **Partial / verified missing.** ListView supports `LargeIcon` + `virtual_rows` + one `ImageList` (`list_view.rs:48-60, 346-387`), but no `set_images` for the large list; `ImageList` immutable (`image/mod.rs:239-307`); items carry list indices only; `Image` has no lazy decode; shared 1024×1024 atlas has no eviction and resets on overflow (`render/atlas.rs:3-18`; `text/mod.rs:152-153, 189-223`; `platform/mod.rs:2810-2832`). | `image/mod.rs`: `ImageList::set/remove` or Arc-shared mutable list; `ListView::set_images` (+ per-item `Image`/thumbnail provider); renderer: atlas eviction/per-image texture + app-side lazy decode/LRU. | S (set_images/ImageList) + L (atlas/lazy) |
| 15 | **Generated record-form layout helpers** (two-column grouped form from schema, `§6.3`) | **Verified missing.** Layout only bounds/anchors/align/autosize (`layout.rs:19-116`); bevel `DESIGN.md:198` lists FlowPanel/GridPanel/Margins/Padding as later. Panel/GroupBox/ScrollBox exist, but every row needs manual coordinates. | `src/layout.rs` + flow/grid container in `widgets/container.rs` with padding/margins and label/value column helpers; or keep layout in EO Studio as a pure function over explicit bounds. | M–L |

Not gaps (verified present, often assumed missing): DockHost shell, document tabs open/close/activate, dirty asterisk (`DirtyMarker::Star`), layout persistence, phase-2 floating/auto-hide; TreeView lazy children/images/selection/double-click/context via `hit_test`; ListView virtual rows/icon modes/groups/subitem images; Grid virtual cells + inline text/check/combo editing; PropertyGrid categories/kinds/colour/ellipsis/nested rows; MessageBox/FileDialog/Find/Color/Font; Canvas/Viewport with wgpu re-export; Memo highlighter/completion/signature sources/decorations/hover hints; `Ui::spawn`/`sender`/timers; headless `Harness` + snapshot tooling.
