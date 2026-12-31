//! Per-project outfit chosen for the item equipment preview.
//!
//! The client draws worn equipment in its own sheet order: hair, boots, armor,
//! hat, weapon and shield/back layers, with the per-graphic hair/hat and
//! back-shield rules (`../eo-verity/client/game-0.3.29k/Sys_players.cpp:542-588`;
//! `docs/rendering/actors.md` §2.1-2.3). The renderer in
//! `eostudio_render::actors::character` already emits those layers in that
//! order; this module only remembers the chosen items and resolves them to
//! their schema-driven doll graphics.

use bevel::{
    BorderStyle, Button, Canvas, ColorRole, ComboBox, ComboStyle, FormId, Handle, Image,
    Key as BevelKey, Label, LinkLabel, ModalResult, Panel, PickList, Rect, Ui,
};
use eostudio::thumbs::{ThumbKey, ThumbService};
use eostudio_core::gfx_lib::SheetKind;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_render::{Appearance, DollGraphic, EquipSlot, Equipment, Gender};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::documents::DocKey;
use crate::editor::preview::{self, RecordPreview};
use crate::editor::ref_field::{self, PickerEntry};
use crate::msg::{Msg, PreviewMsg};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::record_icon;

/// One worn equipment slot the equipment preview can fill besides the piece
/// being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutfitSlot {
    Armor,
    Hat,
    Boots,
    Weapon,
    Shield,
}

impl OutfitSlot {
    /// Slots in control order: armour, hat and boots on the first row, weapon
    /// and shield/back on the second.
    pub const ALL: [Self; 5] = [
        Self::Armor,
        Self::Hat,
        Self::Boots,
        Self::Weapon,
        Self::Shield,
    ];

    /// Position in [`Self::ALL`].
    pub const fn index(self) -> usize {
        match self {
            Self::Armor => 0,
            Self::Hat => 1,
            Self::Boots => 2,
            Self::Weapon => 3,
            Self::Shield => 4,
        }
    }

    /// Human label used by the outfit buttons.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Armor => "Armor",
            Self::Hat => "Hat",
            Self::Boots => "Boots",
            Self::Weapon => "Weapon",
            Self::Shield => "Shield / Back",
        }
    }

    /// Graphics library kind for this slot.
    pub const fn sheet_kind(self) -> SheetKind {
        match self {
            Self::Armor => SheetKind::Armor,
            Self::Hat => SheetKind::Hat,
            Self::Boots => SheetKind::Boots,
            Self::Weapon => SheetKind::Weapon,
            Self::Shield => SheetKind::Shield,
        }
    }

    /// Actor layer for this slot.
    pub const fn equip_slot(self) -> EquipSlot {
        match self {
            Self::Armor => EquipSlot::Armor,
            Self::Hat => EquipSlot::Hat,
            Self::Boots => EquipSlot::Boots,
            Self::Weapon => EquipSlot::Weapon,
            Self::Shield => EquipSlot::Shield,
        }
    }

    /// Maps an actor layer back to an outfit slot.
    pub fn from_equip_slot(slot: EquipSlot) -> Option<Self> {
        match slot {
            EquipSlot::Armor => Some(Self::Armor),
            EquipSlot::Hat => Some(Self::Hat),
            EquipSlot::Boots => Some(Self::Boots),
            EquipSlot::Weapon => Some(Self::Weapon),
            EquipSlot::Shield => Some(Self::Shield),
        }
    }
}

/// The outfit remembered per project in the user's local settings, never in
/// the project files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutfitSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armor: Option<Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hat: Option<Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boots: Option<Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon: Option<Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shield: Option<Key>,
    /// Explicit preview gender; `None` follows the edited armour item's type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub male: Option<bool>,
    /// Skin row in `gfx008`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skin: i64,
    /// Hair style from `gfx009`/`gfx010` (`0` is no hair).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hair_style: i64,
    /// Hair colour block `0..=9`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hair_color: i64,
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

impl OutfitSettings {
    /// The chosen item key for `slot`.
    pub fn key(&self, slot: OutfitSlot) -> Option<&Key> {
        match slot {
            OutfitSlot::Armor => self.armor.as_ref(),
            OutfitSlot::Hat => self.hat.as_ref(),
            OutfitSlot::Boots => self.boots.as_ref(),
            OutfitSlot::Weapon => self.weapon.as_ref(),
            OutfitSlot::Shield => self.shield.as_ref(),
        }
    }

    /// Replaces the chosen item for `slot`.
    pub fn set(&mut self, slot: OutfitSlot, key: Option<Key>) {
        match slot {
            OutfitSlot::Armor => self.armor = key,
            OutfitSlot::Hat => self.hat = key,
            OutfitSlot::Boots => self.boots = key,
            OutfitSlot::Weapon => self.weapon = key,
            OutfitSlot::Shield => self.shield = key,
        }
    }

    /// Appearance for the preview, with `fallback_gender` used until the user
    /// explicitly picks a gender.
    pub fn appearance(&self, fallback_gender: Gender) -> Appearance {
        let gender = match self.male {
            Some(true) => Gender::Male,
            Some(false) => Gender::Female,
            None => fallback_gender,
        };
        Appearance {
            gender,
            skin: self.skin.max(0),
            hair_style: self.hair_style.max(0),
            hair_color: self.hair_color.clamp(0, 9),
        }
    }

    /// Resolves every chosen slot through the project's schema-driven item
    /// types, then overlays `own_doll` so the piece being edited always wins
    /// its slot and updates live from the record.
    pub fn equipment(&self, project: &Project, own_doll: Option<DollGraphic>) -> Equipment {
        let mut equipment = Equipment::none();
        for slot in OutfitSlot::ALL {
            if let Some(key) = self.key(slot)
                && let Some(doll) = resolve_item_doll(project, slot, key)
            {
                assign_equipment(&mut equipment, slot.equip_slot(), doll);
            }
        }
        if let Some(doll) = own_doll
            && let Some(slot) = doll.slot
        {
            assign_equipment(&mut equipment, slot, doll);
        }
        equipment
    }
}

/// Whether `key` is an item whose schema item type uses `slot`'s paperdoll
/// library.
pub fn item_matches_slot(project: &Project, slot: OutfitSlot, key: &Key) -> bool {
    let Some(record) = project.tables.get("items").and_then(|items| items.get(key)) else {
        return false;
    };
    project.item_paperdoll(record) == Some(slot.sheet_kind())
}

/// Resolves one chosen item key to its worn doll graphic, using the item
/// type's `paperdoll` and `doll_field` schema attributes.
pub fn resolve_item_doll(project: &Project, slot: OutfitSlot, key: &Key) -> Option<DollGraphic> {
    let record = project.tables.get("items")?.get(key)?;
    if project.item_paperdoll(record) != Some(slot.sheet_kind()) {
        return None;
    }
    let schema = project.schema("items")?;
    eostudio_render::doll_from_item(record, schema, slot.equip_slot())
}

/// Screen-name for a chosen outfit item; never returns the raw record key.
pub fn item_display_name(project: &Project, slot: OutfitSlot, key: &Key) -> Option<String> {
    if !item_matches_slot(project, slot, key) {
        return None;
    }
    Some(crate::display::record_name(project, "items", key))
}

fn assign_equipment(equipment: &mut Equipment, slot: EquipSlot, doll: DollGraphic) {
    match slot {
        EquipSlot::Armor => equipment.armor = Some(doll),
        EquipSlot::Boots => equipment.boots = Some(doll),
        EquipSlot::Hat => equipment.hat = Some(doll),
        EquipSlot::Weapon => equipment.weapon = Some(doll),
        EquipSlot::Shield => equipment.shield = Some(doll),
    }
}

/// Whether `message` changes the shared outfit or its appearance and therefore
/// has to be persisted and applied to every open preview.
pub(crate) fn preview_message_changes_outfit(message: &PreviewMsg) -> bool {
    matches!(
        message,
        PreviewMsg::ItemGender { .. }
            | PreviewMsg::ItemSkin { .. }
            | PreviewMsg::ItemHair { .. }
            | PreviewMsg::ItemHairColour { .. }
            | PreviewMsg::ItemOutfitClear { .. }
    )
}

/// Outer size and client height of the small Preview Outfit dialog.
const OUTFIT_DIALOG_WIDTH: i32 = 330;
const OUTFIT_DIALOG_CLIENT_HEIGHT: i32 = 296;
const OUTFIT_DIALOG_MARGIN: i32 = 12;
const OUTFIT_LABEL_WIDTH: i32 = 74;
const OUTFIT_CONTROL_X: i32 = 88;
const OUTFIT_ROW_HEIGHT: i32 = 21;
const OUTFIT_ROW_STEP: i32 = 26;
const OUTFIT_TOP: i32 = 12;
const OUTFIT_PIECES_HEADING_Y: i32 = 116;
const OUTFIT_PIECES_Y: i32 = 134;
const OUTFIT_PIECE_STEP: i32 = 25;
const OUTFIT_BUTTON_Y: i32 = 264;
const OUTFIT_BUTTON_WIDTH: i32 = 75;

/// One of the five worn-piece picker fields in the Preview Outfit dialog,
/// built like a normal reference field: a sunken frame, an icon-and-name link,
/// a plain `(none)` label, and a drop arrow, with a transparent focus canvas.
#[derive(Debug, Clone)]
pub struct OutfitPiece {
    #[allow(dead_code)] // inspected by tests and layout checks
    pub label: Handle<Label>,
    pub frame: Handle<Panel>,
    pub focus: Handle<Canvas<Msg>>,
    pub link: Handle<LinkLabel<Msg>>,
    pub none: Handle<Label>,
    pub drop: Handle<Button<Msg>>,
}

/// The open Preview Outfit dialog: real controls for gender, skin, hair,
/// colour, the five worn pieces, Clear and Close.
#[derive(Debug)]
pub struct OutfitDialog {
    pub form: FormId,
    pub doc: DocKey,
    pub own_slot: Option<OutfitSlot>,
    pub gender: Handle<ComboBox<Msg>>,
    pub skin: Handle<ComboBox<Msg>>,
    pub hair: Handle<ComboBox<Msg>>,
    pub colour: Handle<ComboBox<Msg>>,
    pub hair_styles: Vec<i64>,
    pub pieces: [OutfitPiece; 5],
    pub clear: Handle<Button<Msg>>,
    #[allow(dead_code)] // inspected by tests
    pub close: Handle<Button<Msg>>,
    pub picker: Handle<PickList<Msg>>,
    /// The piece whose picker is currently open, if any.
    pub pick_slot: Option<OutfitSlot>,
    /// The rows of the open piece picker, parallel to its `PickList` rows.
    pub pick_entries: Vec<PickerEntry>,
    piece_icons: [Option<ThumbKey>; 5],
}

fn dialog_chrome(ui: &Ui<Msg>) -> (i32, i32) {
    let metrics = ui.theme_metrics();
    let border = metrics.fixed_border_width.max(0);
    let caption = if metrics.fixed_caption_height > 0 {
        metrics.fixed_caption_height
    } else {
        metrics.caption_height
    };
    (2 * border, 2 * border + caption + 1)
}

fn union_rect(left: Rect, right: Rect) -> Rect {
    let x = left.x.min(right.x);
    let y = left.y.min(right.y);
    let right_edge = left.right().max(right.right());
    let bottom = left.bottom().max(right.bottom());
    Rect::new(x, y, right_edge - x, bottom - y)
}

/// Places the dialog beside the preview group (right when it fits, otherwise
/// left), never over it, and keeps it inside the owner window.
fn outfit_dialog_position(
    ui: &Ui<Msg>,
    owner: FormId,
    width: i32,
    height: i32,
    preview: Option<Rect>,
) -> Option<(i32, i32)> {
    let owner_rect = ui.form_rect(owner)?;
    let preview = preview?;
    let margin = 4;
    let gap = 8;
    let min_x = owner_rect.x + margin;
    let max_x = owner_rect.right() - margin - width;
    let right_x = preview.right() + gap;
    let left_x = preview.x - gap - width;
    let x = if right_x <= max_x {
        right_x
    } else if left_x >= min_x {
        left_x
    } else {
        let right_space = max_x - right_x;
        let left_space = left_x - min_x;
        if right_space >= left_space {
            right_x.clamp(min_x, max_x.max(min_x))
        } else {
            left_x.clamp(min_x, max_x.max(min_x))
        }
    };
    let min_y = owner_rect.y + margin;
    let max_y = (owner_rect.bottom() - margin - height).max(min_y);
    let y = preview.y.clamp(min_y, max_y);
    Some((x, y))
}

fn add_outfit_label(form: &mut bevel::FormBuilder<'_, Msg>, text: &str, y: i32) -> Handle<Label> {
    form.add(Label::new(text).show_accel_char(false).bounds(
        OUTFIT_DIALOG_MARGIN,
        y + 4,
        OUTFIT_LABEL_WIDTH - 4,
        14,
    ))
}

#[allow(clippy::too_many_arguments)]
fn show_outfit_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    doc: &DocKey,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    service: Option<&ThumbService>,
    own_slot: Option<OutfitSlot>,
    preview_rect: Option<Rect>,
) -> OutfitDialog {
    let (chrome_w, chrome_h) = dialog_chrome(ui);
    let outer_width = OUTFIT_DIALOG_WIDTH;
    let client_width = outer_width - chrome_w;
    let client_height = OUTFIT_DIALOG_CLIENT_HEIGHT;
    let outer_height = client_height + chrome_h;
    let position = outfit_dialog_position(ui, owner, outer_width, outer_height, preview_rect);
    let control_width = (client_width - OUTFIT_CONTROL_X - OUTFIT_DIALOG_MARGIN).max(80);
    let skin_count = i32::try_from(crate::gfx_preview::body_skins(source).max(1)).unwrap_or(1);
    let hair_styles: Vec<i64> = preview::hair_styles(project)
        .into_iter()
        .map(i64::from)
        .collect();

    let mut form = ui
        .form()
        .caption("Preview Outfit")
        .client_size(client_width, client_height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .on_result({
            let doc = doc.clone();
            move |_| Msg::Preview(PreviewMsg::ItemOutfitDialogClosed { doc: doc.clone() })
        });
    form = match position {
        Some((x, y)) => form.position(x, y),
        None => form.centered(),
    };

    let y_gender = OUTFIT_TOP;
    let y_skin = y_gender + OUTFIT_ROW_STEP;
    let y_hair = y_skin + OUTFIT_ROW_STEP;
    let y_colour = y_hair + OUTFIT_ROW_STEP;

    add_outfit_label(&mut form, "Gender:", y_gender);
    let gender = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .with_accessible_name("Gender")
            .items(["Female", "Male"])
            .bounds(OUTFIT_CONTROL_X, y_gender, control_width, OUTFIT_ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |row| {
                    Msg::Preview(PreviewMsg::ItemGender {
                        doc: doc.clone(),
                        male: row == Some(1),
                    })
                }
            }),
    );

    add_outfit_label(&mut form, "Skin:", y_skin);
    let skin_items: Vec<String> = (1..=skin_count).map(|n| format!("Skin {n}")).collect();
    let skin = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .with_accessible_name("Skin")
            .items(skin_items)
            .bounds(OUTFIT_CONTROL_X, y_skin, control_width, OUTFIT_ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |row| {
                    Msg::Preview(PreviewMsg::ItemSkin {
                        doc: doc.clone(),
                        skin: row.unwrap_or(0) as i64,
                    })
                }
            }),
    );

    add_outfit_label(&mut form, "Hair:", y_hair);
    let mut hair_items = vec!["No Hair".to_owned()];
    hair_items.extend(hair_styles.iter().map(|style| format!("Style {style}")));
    let hair_choices = hair_styles.clone();
    let hair = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .with_accessible_name("Hair")
            .items(hair_items)
            .bounds(OUTFIT_CONTROL_X, y_hair, control_width, OUTFIT_ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |row| {
                    let style = match row {
                        Some(index) if index > 0 => {
                            hair_choices.get(index - 1).copied().unwrap_or(0)
                        }
                        _ => 0,
                    };
                    Msg::Preview(PreviewMsg::ItemHair {
                        doc: doc.clone(),
                        style,
                    })
                }
            }),
    );

    add_outfit_label(&mut form, "Color:", y_colour);
    let colour_items: Vec<String> = (1..=10).map(|n| n.to_string()).collect();
    let colour = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .with_accessible_name("Color")
            .items(colour_items)
            .bounds(OUTFIT_CONTROL_X, y_colour, control_width, OUTFIT_ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |row| {
                    Msg::Preview(PreviewMsg::ItemHairColour {
                        doc: doc.clone(),
                        colour: row.unwrap_or(0) as i64,
                    })
                }
            }),
    );

    form.add(
        Label::new("Worn pieces")
            .show_accel_char(false)
            .bold(true)
            .bounds(OUTFIT_DIALOG_MARGIN, OUTFIT_PIECES_HEADING_Y, 200, 14),
    );

    let mut pieces_vec = Vec::with_capacity(5);
    for slot in OutfitSlot::ALL {
        let y = OUTFIT_PIECES_Y + slot.index() as i32 * OUTFIT_PIECE_STEP;
        let label = form.add(
            Label::new(format!("{}:", slot.label()))
                .show_accel_char(false)
                .bounds(OUTFIT_DIALOG_MARGIN, y + 4, OUTFIT_LABEL_WIDTH - 4, 14),
        );
        let frame = form.add(
            Panel::new()
                .bevel_outer(bevel::Bevel::None)
                .field(true)
                .bounds(OUTFIT_CONTROL_X, y, control_width, OUTFIT_ROW_HEIGHT),
        );
        let none = form.add(
            Label::new("(none)")
                .auto_size(false)
                .show_accel_char(false)
                .text_color(ColorRole::WindowText)
                .bounds(
                    OUTFIT_CONTROL_X + 5,
                    y + 3,
                    (control_width - 24).max(10),
                    14,
                ),
        );
        let focus = form.add(
            Canvas::new()
                .bounds(
                    OUTFIT_CONTROL_X + 2,
                    y + 1,
                    (control_width - 23).max(10),
                    OUTFIT_ROW_HEIGHT - 2,
                )
                .focusable(true)
                .with_accessible_name(format!("{} piece", slot.label()))
                .on_key({
                    let doc = doc.clone();
                    move |event| {
                        if !event.pressed {
                            return None;
                        }
                        let activate = matches!(event.key, BevelKey::Enter | BevelKey::Space)
                            || (event.key == BevelKey::Down && event.modifiers.alt);
                        activate.then(|| {
                            Msg::Preview(PreviewMsg::ItemOutfitPick {
                                doc: doc.clone(),
                                slot,
                            })
                        })
                    }
                }),
        );
        let link = form.add(
            LinkLabel::new("")
                .auto_size(false)
                .tab_stop(false)
                .image(table_icon("items"))
                .bounds(
                    OUTFIT_CONTROL_X + 4,
                    y + 1,
                    (control_width - 25).max(10),
                    18,
                )
                .on_click(Msg::Preview(PreviewMsg::ItemOutfitPick {
                    doc: doc.clone(),
                    slot,
                })),
        );
        let drop = form.add(
            Button::new("")
                .frameless(true)
                .image(crate::art::drop_arrow())
                .with_hint("Choose a record (Alt+Down)")
                .with_accessible_name(format!("Choose {}", slot.label()))
                .bounds(
                    OUTFIT_CONTROL_X + control_width - 22,
                    y,
                    22,
                    OUTFIT_ROW_HEIGHT,
                )
                .on_click(Msg::Preview(PreviewMsg::ItemOutfitPick {
                    doc: doc.clone(),
                    slot,
                })),
        );
        pieces_vec.push(OutfitPiece {
            label,
            frame,
            focus,
            link,
            none,
            drop,
        });
    }
    let pieces: [OutfitPiece; 5] = pieces_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("five outfit piece fields"));

    let clear = form.add(
        Button::new("Clear")
            .with_accessible_name("Clear")
            .bounds(
                OUTFIT_DIALOG_MARGIN,
                OUTFIT_BUTTON_Y,
                OUTFIT_BUTTON_WIDTH,
                23,
            )
            .on_click(Msg::Preview(PreviewMsg::ItemOutfitClear {
                doc: doc.clone(),
            })),
    );
    let close = form.add(
        Button::new("Close")
            .with_accessible_name("Close")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Ok)
            .bounds(
                client_width - OUTFIT_DIALOG_MARGIN - OUTFIT_BUTTON_WIDTH,
                OUTFIT_BUTTON_Y,
                OUTFIT_BUTTON_WIDTH,
                23,
            ),
    );
    let picker = form.add(
        PickList::new()
            .with_accessible_name("Choose a worn item")
            .with_placeholder("Filter\u{2026}")
            .visible_rows(9)
            .width(280)
            .with_empty_text("No matching records")
            .on_pick({
                let doc = doc.clone();
                move |row| {
                    Msg::Preview(PreviewMsg::ItemOutfitPicked {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_cancel({
                let doc = doc.clone();
                Msg::Preview(PreviewMsg::ItemOutfitPickCancelled { doc })
            }),
    );

    let mut dialog = OutfitDialog {
        form: form.id(),
        doc: doc.clone(),
        own_slot,
        gender,
        skin,
        hair,
        colour,
        hair_styles,
        pieces,
        clear,
        close,
        picker,
        pick_slot: None,
        pick_entries: Vec::new(),
        piece_icons: [None, None, None, None, None],
    };
    refresh_outfit_dialog_controls(ui, &mut dialog, project, source, service);
    ui.focus(gender);
    dialog
}

/// Refreshes the dialog's controls from the current project outfit and record.
fn refresh_outfit_dialog_controls(
    ui: &mut Ui<Msg>,
    dialog: &mut OutfitDialog,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    service: Option<&ThumbService>,
) {
    let outfit = source.project_outfit();
    let record = match &dialog.doc {
        DocKey::Record { table, key } => project
            .tables
            .get(table)
            .and_then(|records| records.get(key)),
        _ => None,
    };
    let appearance = preview::item_preview_appearance(source, project, record, &outfit);
    ui[dialog.gender].set_selected(Some(if appearance.gender == Gender::Male {
        1
    } else {
        0
    }));
    let skin_count = i64::from(crate::gfx_preview::body_skins(source).max(1));
    ui[dialog.skin].set_selected(Some(
        appearance.skin.clamp(0, skin_count.saturating_sub(1)) as usize
    ));
    let hair_row = if appearance.hair_style <= 0 {
        0
    } else {
        dialog
            .hair_styles
            .iter()
            .position(|style| *style == appearance.hair_style)
            .map_or(0, |index| index + 1)
    };
    ui[dialog.hair].set_selected(Some(hair_row));
    ui[dialog.colour].set_selected(Some(appearance.hair_color.clamp(0, 9) as usize));

    for slot in OutfitSlot::ALL {
        let index = slot.index();
        let piece = dialog.pieces[index].clone();
        if dialog.own_slot == Some(slot) {
            ui[piece.frame].set_enabled(false);
            ui[piece.focus].set_visible(false);
            ui[piece.focus].set_enabled(false);
            ui[piece.link].set_visible(false);
            ui[piece.none].set_caption("this item");
            ui[piece.none].set_enabled(false);
            ui[piece.none].set_visible(true);
            ui[piece.drop].set_enabled(false);
            ui[piece.frame].set_enabled(false);
            ui[piece.focus].set_accessible_description(format!("{}: this item", slot.label()));
            dialog.piece_icons[index] = None;
            continue;
        }
        let selected = outfit.key(slot).and_then(|key| {
            let name = item_display_name(project, slot, key)?;
            let record = project.tables.get("items")?.get(key)?;
            let icon_key = record_icon(project, "items", record);
            Some((name, icon_key))
        });
        match selected {
            Some((name, icon_key)) => {
                ui[piece.frame].set_enabled(true);
                ui[piece.focus].set_visible(true);
                ui[piece.focus].set_enabled(true);
                if ui[piece.link].caption() != name {
                    ui[piece.link].set_caption(name.clone());
                }
                ui[piece.link].set_visible(true);
                ui[piece.link].set_enabled(true);
                ui[piece.none].set_visible(false);
                ui[piece.drop].set_enabled(true);
                update_piece_icon(ui, dialog, index, icon_key, service);
                ui[piece.focus].set_accessible_name(format!("{} piece", slot.label()));
                ui[piece.focus].set_accessible_description(format!("{}: {name}", slot.label()));
                ui[piece.link].set_accessible_name(format!("{}: {name}", slot.label()));
            }
            None => {
                ui[piece.frame].set_enabled(true);
                ui[piece.focus].set_visible(true);
                ui[piece.focus].set_enabled(true);
                ui[piece.link].set_visible(false);
                ui[piece.none].set_caption("(none)");
                ui[piece.none].set_enabled(true);
                ui[piece.none].set_visible(true);
                ui[piece.drop].set_enabled(true);
                update_piece_icon(ui, dialog, index, None, service);
                ui[piece.focus].set_accessible_name(format!("{} piece", slot.label()));
                ui[piece.focus].set_accessible_description(format!("{}: (none)", slot.label()));
            }
        }
    }
    ui[dialog.clear].set_enabled(outfit != OutfitSettings::default());
}

fn update_piece_icon(
    ui: &mut Ui<Msg>,
    dialog: &mut OutfitDialog,
    index: usize,
    icon_key: Option<ThumbKey>,
    service: Option<&ThumbService>,
) {
    if dialog.piece_icons[index] == icon_key {
        return;
    }
    dialog.piece_icons[index] = icon_key.clone();
    let fallback = table_icon("items");
    let image = match (&icon_key, service) {
        (Some(key), Some(service)) => service
            .request(key.clone())
            .unwrap_or_else(|| fallback.clone()),
        _ => fallback,
    };
    ui[dialog.pieces[index].link].set_image(Some(image));
}

/// Opens the Preview Outfit dialog beside the item preview group.
pub(crate) fn open_outfit_dialog(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey) {
    if app.outfit_dialog.is_some() {
        return;
    }
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(source) = app.bitmaps.clone() else {
        return;
    };
    let (own_slot, preview_rect) = {
        let Some(document) = app.documents.iter().find(|document| &document.key == doc) else {
            return;
        };
        let Some(editor) = document.editor.as_ref() else {
            return;
        };
        let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
            return;
        };
        let own_slot = item
            .state
            .borrow()
            .equipment
            .and_then(|doll| doll.slot)
            .and_then(OutfitSlot::from_equip_slot);
        let mut rect = ui.widget_rect(item.group);
        if let Some(controls) = ui.widget_rect(item.controls_panel) {
            rect = Some(match rect {
                Some(rect) => union_rect(rect, controls),
                None => controls,
            });
        }
        (own_slot, rect)
    };
    let service = app.ref_ui.service.as_ref();
    let dialog = show_outfit_dialog(
        ui,
        app.form,
        doc,
        project.as_ref(),
        &source,
        service,
        own_slot,
        preview_rect,
    );
    app.outfit_dialog = Some(dialog);
}

/// Closes the Preview Outfit dialog and returns focus to the Outfit... button.
pub(crate) fn close_outfit_dialog(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey) {
    let Some(dialog) = app.outfit_dialog.take() else {
        return;
    };
    if &dialog.doc != doc {
        app.outfit_dialog = Some(dialog);
        return;
    }
    ui.close_pick_list(dialog.picker);
    if let Some(button) = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.preview.as_ref())
        .and_then(|preview| match preview {
            RecordPreview::Item(item) => Some(item.outfit_button),
            _ => None,
        })
    {
        ui.focus(button);
    }
}

/// Opens the dialog's own record picker for one worn piece.
pub(crate) fn open_outfit_dialog_picker(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    slot: OutfitSlot,
) {
    if app
        .outfit_dialog
        .as_ref()
        .is_none_or(|dialog| &dialog.doc != doc || dialog.own_slot == Some(slot))
    {
        return;
    }
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let service = app.ref_ui.service.as_ref();
    let (entries, rows) = ref_field::build_outfit_picker_rows(project.as_ref(), slot, service);
    let current = app
        .bitmaps
        .as_ref()
        .and_then(|source| source.project_outfit().key(slot).cloned());
    let selected = current
        .and_then(|key| {
            entries
                .iter()
                .position(|entry| entry.key.as_ref() == Some(&key))
        })
        .or(Some(0));
    let Some(dialog) = app.outfit_dialog.as_mut() else {
        return;
    };
    dialog.pick_slot = Some(slot);
    dialog.pick_entries = entries;
    ui[dialog.picker].set_rows(rows);
    ui[dialog.picker].set_filter("");
    if let Some(index) = selected {
        ui[dialog.picker].set_selected(Some(index));
    }
    let anchor = dialog.pieces[slot.index()].frame;
    ui.open_pick_list_below(dialog.picker, anchor);
}

/// Applies a picked row from the dialog's piece picker.
pub(crate) fn pick_outfit_dialog_row(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey, row: usize) {
    let Some((slot, key, focus)) = app.outfit_dialog.as_ref().and_then(|dialog| {
        if &dialog.doc != doc {
            return None;
        }
        let slot = dialog.pick_slot?;
        let key = dialog.pick_entries.get(row)?.key.clone();
        Some((slot, key, dialog.pieces[slot.index()].focus))
    }) else {
        return;
    };
    if let Some(picker) = app.outfit_dialog.as_ref().map(|dialog| dialog.picker) {
        ui.close_pick_list(picker);
    }
    if let Some(dialog) = app.outfit_dialog.as_mut() {
        dialog.pick_slot = None;
        dialog.pick_entries.clear();
    }
    pick_outfit_slot(app, ui, slot, key);
    if app.outfit_dialog.is_some() {
        ui.focus(focus);
    }
}

/// Cancels the dialog's piece picker and returns focus to its piece field.
pub(crate) fn cancel_outfit_dialog_picker(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey) {
    let Some((focus, picker)) = app.outfit_dialog.as_ref().and_then(|dialog| {
        if &dialog.doc != doc {
            return None;
        }
        let slot = dialog.pick_slot?;
        Some((dialog.pieces[slot.index()].focus, dialog.picker))
    }) else {
        return;
    };
    ui.close_pick_list(picker);
    if let Some(dialog) = app.outfit_dialog.as_mut() {
        dialog.pick_slot = None;
        dialog.pick_entries.clear();
    }
    ui.focus(focus);
}

/// Refreshes the Preview Outfit dialog's fields after an outfit or item change.
fn refresh_outfit_dialog(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(source) = app.bitmaps.clone() else {
        return;
    };
    let App {
        outfit_dialog,
        ref_ui,
        ..
    } = app;
    let Some(dialog) = outfit_dialog.as_mut() else {
        return;
    };
    refresh_outfit_dialog_controls(
        ui,
        dialog,
        project.as_ref(),
        &source,
        ref_ui.service.as_ref(),
    );
}

/// Updates the Preview Outfit dialog's piece icons and open picker rows when a
/// thumbnail finishes decoding.
pub(crate) fn apply_outfit_thumb_ready(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &ThumbKey,
    image: &Image,
) {
    let Some(dialog) = app.outfit_dialog.as_mut() else {
        return;
    };
    for slot in OutfitSlot::ALL {
        let index = slot.index();
        if dialog.piece_icons[index].as_ref() == Some(key) {
            ui[dialog.pieces[index].link].set_image(Some(image.clone()));
        }
    }
    if dialog.pick_slot.is_none() {
        return;
    }
    let matches: Vec<usize> = dialog
        .pick_entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| (entry.icon_key.as_ref() == Some(key)).then_some(index))
        .collect();
    for index in matches {
        ui[dialog.picker].set_row_image(index, Some(image.clone()));
    }
}

/// Applies one picker result to the shared outfit, saves it and refreshes all
/// item and paint previews.
pub(crate) fn pick_outfit_slot(
    app: &mut App,
    ui: &mut Ui<Msg>,
    slot: OutfitSlot,
    key: Option<Key>,
) {
    let Some(source) = app.bitmaps.as_ref() else {
        return;
    };
    let mut outfit = source.project_outfit();
    outfit.set(slot, key);
    source.set_project_outfit(outfit);
    outfit_changed(app, ui);
}

/// Persists the current shared outfit and refreshes every open item and paint
/// preview after an appearance or outfit change.
pub(crate) fn outfit_changed(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(outfit) = app.bitmaps.as_ref().map(|source| source.project_outfit()) else {
        return;
    };
    if let Some(project_key) = app.current_project_key.clone()
        && app.settings.outfit_for(&project_key) != outfit
    {
        app.settings.set_outfit(&project_key, outfit);
        app.save_settings(ui);
    }
    refresh_outfit_views(app, ui);
    refresh_outfit_dialog(app, ui);
}

/// Refreshes every open item equipment preview and paperdoll Paint preview
/// from the shared project outfit. The Paint preview uses the live draft
/// pixels while a paperdoll sheet is being painted.
fn refresh_outfit_views(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(source) = app.bitmaps.clone() else {
        return;
    };
    for document in &mut app.documents {
        if let Some(editor) = document.editor.as_mut()
            && let Some(preview) = editor.preview.as_ref()
            && matches!(preview, RecordPreview::Item(_))
        {
            let table = editor.target.table.clone();
            let key = editor.target.key.clone();
            crate::editor::preview::refresh_preview(ui, &table, &key, preview, &project);
        }
        if let Some(paint) = document.paint.as_mut() {
            crate::gfx_paint_doc::refresh_paint_preview(ui, paint, &project, &source);
        }
    }
}

/// Follows an item rename in the saved project outfit.
pub(crate) fn item_record_renamed(app: &mut App, ui: &mut Ui<Msg>, old: &Key, new: &Key) {
    let Some(source) = app.bitmaps.as_ref() else {
        return;
    };
    let mut outfit = source.project_outfit();
    let mut changed = false;
    let slots: Vec<OutfitSlot> = OutfitSlot::ALL
        .into_iter()
        .filter(|slot| outfit.key(*slot) == Some(old))
        .collect();
    for slot in slots {
        outfit.set(slot, Some(new.clone()));
        changed = true;
    }
    if changed {
        source.set_project_outfit(outfit);
        outfit_changed(app, ui);
    }
}
