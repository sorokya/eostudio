//! Small preview helper for a single actor (`M4 R3`).
//!
//! The record editor later shows an NPC or item-on-character preview in a
//! fixed-size viewport. [`ActorPreview`] keeps the preview size, a fixed tile
//! anchor in view space and the clear colour, and builds a one-actor
//! [`Scene`] from the actor builders.

use crate::types::{BitmapSource, CLIENT_CLEAR, Scene, Sprite};

use super::npc::npc_sprites;
use super::{Appearance, CharacterAction, Direction, Equipment, NpcAction, character_sprites};

/// One-actor preview scene builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActorPreview {
    pub width: u32,
    pub height: u32,
    /// The tile's top-left origin in view space (`docs/rendering/map.md` §2.2).
    pub anchor: (i32, i32),
    /// Scene clear colour; the client clears to [`CLIENT_CLEAR`].
    pub clear: Option<[u8; 3]>,
}

impl ActorPreview {
    /// Creates a preview with the 64x32 tile diamond centred in the view.
    ///
    /// The default tile anchor puts the tile's top-left at
    /// `(width / 2 - 32, height / 2 - 16)` (`docs/rendering/map.md` §2.2:
    /// the diamond spans `(0,0)-(64,32)` from the tile origin). Both actor
    /// builders place the actor on that fixed tile.
    pub const fn new(width: u32, height: u32) -> Self {
        let width_i32 = width as i32;
        let height_i32 = height as i32;
        Self {
            width,
            height,
            anchor: (width_i32 / 2 - 32, height_i32 / 2 - 16),
            clear: Some(CLIENT_CLEAR),
        }
    }

    /// Creates a preview with an explicit tile anchor in view space.
    pub const fn with_anchor(width: u32, height: u32, anchor: (i32, i32)) -> Self {
        Self {
            width,
            height,
            anchor,
            clear: Some(CLIENT_CLEAR),
        }
    }

    /// Replaces the scene clear colour.
    pub const fn with_clear(mut self, clear: Option<[u8; 3]>) -> Self {
        self.clear = clear;
        self
    }

    /// Wraps actor sprites in a preview scene with this preview's clear colour.
    pub fn scene(&self, sprites: Vec<Sprite>) -> Scene {
        Scene {
            sprites,
            lines: Vec::new(),
            clear: self.clear,
        }
    }

    /// Builds a one-NPC preview scene, taking the `gfx021` frame size from
    /// `source`.
    pub fn npc_scene(
        &self,
        graphic: i64,
        direction: Direction,
        action: NpcAction,
        frame: u8,
        alpha: Option<u8>,
        source: &dyn BitmapSource,
    ) -> Scene {
        self.scene(npc_sprites(
            graphic,
            direction,
            action,
            frame,
            self.anchor,
            alpha,
            source,
        ))
    }

    /// Builds a one-character preview scene.
    pub fn character_scene(
        &self,
        appearance: Appearance,
        equipment: Equipment,
        direction: Direction,
        action: CharacterAction,
        frame: u8,
        source: &dyn BitmapSource,
    ) -> Scene {
        self.scene(character_sprites(
            appearance,
            equipment,
            direction,
            action,
            frame,
            self.anchor,
            source,
        ))
    }
}

/// Convenience one-actor scene with the client clear colour and a tile
/// `anchor` (`docs/rendering/actors.md` §1).
pub fn npc_scene(
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    anchor: (i32, i32),
    alpha: Option<u8>,
    source: &dyn BitmapSource,
) -> Scene {
    Scene {
        sprites: npc_sprites(graphic, direction, action, frame, anchor, alpha, source),
        lines: Vec::new(),
        clear: Some(CLIENT_CLEAR),
    }
}

/// Convenience one-actor scene with the client clear colour and a tile
/// `anchor` (`docs/rendering/actors.md` §2).
pub fn character_scene(
    appearance: Appearance,
    equipment: Equipment,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
    anchor: (i32, i32),
    source: &dyn BitmapSource,
) -> Scene {
    Scene {
        sprites: character_sprites(
            appearance, equipment, direction, action, frame, anchor, source,
        ),
        lines: Vec::new(),
        clear: Some(CLIENT_CLEAR),
    }
}
