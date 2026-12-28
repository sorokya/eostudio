//! Per-project outfit chosen for the item equipment preview.
//!
//! The client draws worn equipment in its own sheet order: hair, boots, armor,
//! hat, weapon and shield/back layers, with the per-graphic hair/hat and
//! back-shield rules (`../eo-verity/client/game-0.3.29k/Sys_players.cpp:542-588`;
//! `docs/rendering/actors.md` §2.1-2.3). The renderer in
//! `eostudio_render::actors::character` already emits those layers in that
//! order; this module only remembers the chosen items and resolves them to
//! their schema-driven doll graphics.

use bevel::{Point, Ui};
use eostudio_core::gfx_lib::SheetKind;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_render::{Appearance, DollGraphic, EquipSlot, Equipment, Gender};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::documents::DocKey;
use crate::editor::preview::RecordPreview;
use crate::editor::ref_field::RefUi;
use crate::msg::{Msg, PreviewMsg};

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
            Self::Armor => "Armour",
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
            | PreviewMsg::ItemOutfitPanelClick { .. }
    )
}

/// Opens the shared record picker for one outfit slot, anchored at that slot's
/// button in the item preview controls.
pub(crate) fn open_outfit_picker(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey, slot: OutfitSlot) {
    let Some(button) = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.preview.as_ref())
        .and_then(|preview| match preview {
            RecordPreview::Item(item) => Some(item.outfit_panel),
            _ => None,
        })
    else {
        return;
    };
    let Some(rect) = ui.widget_rect(button) else {
        return;
    };
    let Some(origin) = ui.form_client_origin(app.form) else {
        return;
    };
    let anchor = rect.translate(Point::new(-origin.x, -origin.y));
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let current = app
        .bitmaps
        .as_ref()
        .and_then(|source| source.project_outfit().key(slot).cloned());
    let RefUi { picker, service } = &mut app.ref_ui;
    picker.open_outfit(
        ui,
        &project,
        service.as_ref(),
        doc.clone(),
        slot,
        current.as_ref(),
        anchor,
    );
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
        if let Some(paint) = document.paint.as_ref()
            && eostudio_core::gfx_lib::paperdoll_slot(&paint.file).is_some()
        {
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

/// Leaves the slot empty when an item in the saved outfit is deleted.
pub(crate) fn item_record_deleted(app: &mut App, ui: &mut Ui<Msg>, key: &Key) {
    let Some(source) = app.bitmaps.as_ref() else {
        return;
    };
    let mut outfit = source.project_outfit();
    let mut changed = false;
    let slots: Vec<OutfitSlot> = OutfitSlot::ALL
        .into_iter()
        .filter(|slot| outfit.key(*slot) == Some(key))
        .collect();
    for slot in slots {
        outfit.set(slot, None);
        changed = true;
    }
    if changed {
        source.set_project_outfit(outfit);
        outfit_changed(app, ui);
    }
}
