//! The client's 6 ms tick clock and animation frame helpers (M4 R1a).
//!
//! The 0.3.29K client arms a 6 ms multimedia timer
//! (`timeSetEvent(6, 0, MMTimerProc, 0, TIME_PERIODIC)`,
//! `TMainForm.cpp:498-503`). Every callback increments `timer_ticks`
//! (`TMainForm.cpp:1334-1337`). Map tile frames advance on every 100th tick
//! (`TMainForm.cpp:1440-1445`) and actor/effect animation runs on every 20th
//! tick (`TMainForm.cpp:1347-1354`). All helpers here are pure functions of
//! that tick count; the application supplies elapsed time via
//! [`Clock::from_elapsed`] and never this module reading a wall clock.

use std::time::Duration;

/// The fast timer period in milliseconds (`TMainForm.cpp:500`).
pub const TICK_MS: u64 = 6;
/// Fast-timer ticks between animation passes (`timer_ticks % 20 == 0`,
/// `TMainForm.cpp:1347-1354`).
pub const ANIMATE_TICKS: u64 = 20;
/// Fast-timer ticks between map tile-frame advances
/// (`timer_ticks % 100 == 0`, `TMainForm.cpp:1440-1445`).
pub const MAP_FRAME_TICKS: u64 = 100;
/// Number of frames in a map tile/wall animated sheet
/// (`MapController::AdvanceTileFrame`, `Mapprotection.cpp:48-65`).
pub const MAP_FRAME_COUNT: u64 = 4;

/// A pure tick counter using the client's 6 ms fast timer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Clock {
    ticks: u64,
}

/// Effect frame/loop counts from the client's magic mapper
/// (`Sys_magicmap.cpp:119-228`, `docs/rendering/effects.md` §3.2-3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectTiming {
    pub frames: u8,
    pub loops: u8,
}

/// Returns the frame and loop counts for an effect id from a table.
pub fn effect_timing_with(
    tables: &eostudio_core::client_tables::ClientTables,
    effect_id: u8,
) -> Option<EffectTiming> {
    let row = tables.effect(effect_id)?;
    if row.id == 0 {
        return None;
    }
    if !row.behind && !row.blend && !row.front {
        return None;
    }
    let frames = u8::try_from(row.frames).ok()?;
    let loops = u8::try_from(row.loops).ok()?;
    Some(EffectTiming { frames, loops })
}

/// Returns the frame and loop counts for effect ids using the default 0.3.x
/// tables. Ids outside the client's initialised range return `None`.
pub fn effect_timing(effect_id: u8) -> Option<EffectTiming> {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    effect_timing_with(&tables, effect_id)
}

impl Clock {
    /// A clock at an exact fast-timer tick count.
    pub const fn from_ticks(ticks: u64) -> Self {
        Self { ticks }
    }

    /// Converts elapsed wall time supplied by the caller into whole 6 ms ticks.
    /// This reads no clock itself.
    pub fn from_elapsed(elapsed: Duration) -> Self {
        let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        Self {
            ticks: millis / TICK_MS,
        }
    }

    /// Convenience for callers that track elapsed milliseconds.
    pub const fn from_millis(millis: u64) -> Self {
        Self {
            ticks: millis / TICK_MS,
        }
    }

    /// Total fast-timer ticks elapsed.
    pub const fn ticks(self) -> u64 {
        self.ticks
    }

    /// Advances the clock by `ticks` (saturating). No wall clock is read.
    pub fn advance(&mut self, ticks: u64) {
        self.ticks = self.ticks.saturating_add(ticks);
    }

    /// Advances by caller-supplied elapsed time rounded down to whole 6 ms
    /// ticks.
    pub fn advance_elapsed(&mut self, elapsed: Duration) {
        let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        self.advance(millis / TICK_MS);
    }

    /// Number of completed 120 ms animation passes
    /// (`timer_ticks % 20 == 0`, `TMainForm.cpp:1347-1354`).
    pub const fn animate_passes(self) -> u64 {
        self.ticks / ANIMATE_TICKS
    }

    /// Number of animation passes between `started_at` and this tick.
    ///
    /// Animation runs on absolute ticks divisible by 20, so a start at any
    /// tick between two passes sees the next pass. The difference of the
    /// floored pass counters gives the number of passes that have run.
    pub const fn passes_since(self, started_at: u64) -> u64 {
        (self.ticks / ANIMATE_TICKS).saturating_sub(started_at / ANIMATE_TICKS)
    }

    /// Current map tile animation frame (0..=3).
    ///
    /// `MapController::AdvanceTileFrame` increments `tile_frame` and wraps it
    /// from 4 to 0 on every 100th fast tick, because
    /// `HandleMMTimerEvent` calls `map->AdvanceTileFrame()` when
    /// `timer_ticks % 100 == 0` (`TMainForm.cpp:1440-1445`;
    /// `Mapprotection.cpp:48-65`; `docs/rendering/map.md` §6.2). One frame is
    /// nominally 600 ms.
    pub const fn map_tile_frame(self) -> u8 {
        ((self.ticks / MAP_FRAME_TICKS) % MAP_FRAME_COUNT) as u8
    }

    /// Current wall animation frame (0..=3).
    ///
    /// Ground tiles and down/right walls share the single global
    /// `map->tile_frame` (`TMainForm.cpp:1574,2266,2288`;
    /// `docs/rendering/map.md` §6.1), so this equals [`Self::map_tile_frame`].
    pub const fn map_wall_frame(self) -> u8 {
        self.map_tile_frame()
    }

    /// Whether a map-tile bitmap is treated as animated at load time.
    ///
    /// `TileResource::LoadSurface` sets `is_animated = true` when
    /// `size.x >= 250` (`Gfx_tile.cpp:69-70`; `docs/rendering/map.md` §6.1).
    pub const fn tile_is_animated(width: u32) -> bool {
        width >= 250
    }

    /// Whether a wall bitmap is treated as animated at load time.
    ///
    /// `WallResource::LoadSurface` sets `is_animated = true` when
    /// `size.x >= 120` (`Gfx_wall.cpp:69-70`; `docs/rendering/map.md` §6.1).
    pub const fn wall_is_animated(width: u32) -> bool {
        width >= 120
    }

    /// The raw NPC `idle_frame` counter after the current number of animation
    /// passes: 0, 1, 2, 3 or 255.
    ///
    /// `Npcs::Animate` increments the unsigned `idle_frame` on every pass and
    /// sets it to 255 when it exceeds 3, so from the initial 0 the values are
    /// 1, 2, 3, 255, 0, ... (`Sys_npcs.cpp:345-353`; `docs/rendering/map.md`
    /// §6.3, `docs/rendering/actors.md` §1.4). Graphics without
    /// `has_idle_animation` stay at 0.
    pub const fn npc_idle_raw_frame(self, has_idle_animation: bool) -> u8 {
        if !has_idle_animation {
            return 0;
        }
        // Starting state is 0; after each pass: 1, 2, 3, 255, 0, repeating.
        const CYCLE: [u8; 5] = [0, 1, 2, 3, 255];
        CYCLE[(self.animate_passes() % 5) as usize]
    }

    /// Standing NPC sheet frame: 0 or 1.
    ///
    /// `Gfx_global_npcs.cpp:167-184` draws sheet frame 1 when
    /// `npc.idle_frame > 1`, else frame 0 (`docs/rendering/actors.md` §1.3).
    /// With `has_idle_animation` false this is always 0.
    pub const fn npc_idle_frame(self, has_idle_animation: bool) -> u8 {
        if self.npc_idle_raw_frame(has_idle_animation) > 1 {
            1
        } else {
            0
        }
    }

    /// NPC walk step after an action started at `started_at`, or `None` when
    /// the walk has finished.
    ///
    /// The client sets `walk_frame = -1` when a step starts and increments it
    /// on each animation pass while `<= 2`: the four visible passes draw
    /// `walk_frame` 0, 1, 2, 3 (sheet frames `walk_frame + 2`), and the fifth
    /// pass clears `walking` (`Sys_npcs.cpp:375-398`;
    /// `Gfx_global_npcs.cpp:151-165`; `docs/rendering/actors.md` §1.4).
    pub const fn npc_walk_frame(self, started_at: u64) -> Option<u8> {
        action_step(self.passes_since(started_at))
    }

    /// NPC attack step after an action started at `started_at`, or `None`
    /// when the attack has finished.
    ///
    /// `attack_frame` starts at -1 and advances 0, 1, 2, 3 on the four passes,
    /// then the fifth pass clears `attacking` (`Sys_npcs.cpp:399-419`).
    /// Drawing maps step 0 to sheet frame 6 and steps 1..=3 to sheet frame 7
    /// with the attack offset (`Gfx_global_npcs.cpp:50-96`;
    /// `docs/rendering/actors.md` §1.3-1.4).
    pub const fn npc_attack_frame(self, started_at: u64) -> Option<u8> {
        action_step(self.passes_since(started_at))
    }

    /// NPC alternate-attack step after an action started at `started_at`, or
    /// `None` when it has finished.
    ///
    /// Same 0..=3 counter as the normal attack (`Sys_npcs.cpp:421-442`).
    /// `Gfx_global_npcs.cpp:98-111` draws sheet frame 8 only while
    /// `alt_attack_frame <= 2`; step 3 falls through to the standing branch
    /// (`docs/rendering/actors.md` §1.3-1.4).
    pub const fn npc_alt_attack_frame(self, started_at: u64) -> Option<u8> {
        action_step(self.passes_since(started_at))
    }

    /// Player walk step after a step started at `started_at`, or `None` when
    /// the step has finished.
    ///
    /// `walk_frame` runs 0, 1, 2, 3 on four passes (drawing sheet frames
    /// 1..=4) and the fifth pass clears `walking`
    /// (`Sys_players.cpp:186-198`; `docs/rendering/actors.md` §2.5).
    pub const fn player_walk_frame(self, started_at: u64) -> Option<u8> {
        action_step(self.passes_since(started_at))
    }

    /// Player melee/ranged attack step after an attack started at
    /// `started_at`, or `None` when the attack has finished.
    ///
    /// `attack_frame` runs 0, 1, 2, 3 on four passes; the fifth pass clears
    /// `attacking` (`Sys_players.cpp:199-205,250-280`;
    /// `docs/rendering/actors.md` §2.5). Melee draws sheet slot 5 for step 0
    /// and slot 6 for steps 1..=3; ranged draws slot 10 for steps 1..=2 and
    /// standing for 0/3 (`Gfx_global_sprites.cpp:480-595`).
    pub const fn player_attack_frame(self, started_at: u64) -> Option<u8> {
        action_step(self.passes_since(started_at))
    }

    /// Player spell-cast step after a cast started at `started_at`, or `None`
    /// when the cast has finished.
    ///
    /// `cast_frame` runs 0, 1, 2, 3 on four passes; the fifth pass clears
    /// `casting` (`Sys_players.cpp:281-298`;
    /// `docs/rendering/actors.md` §2.5). Steps 0..=2 draw sheet slot 7; step
    /// 3 draws standing (`Gfx_global_sprites.cpp:679-704`).
    pub const fn player_cast_frame(self, started_at: u64) -> Option<u8> {
        action_step(self.passes_since(started_at))
    }

    /// Player jump step after a jump started at `started_at`, or `None` when
    /// the jump has finished.
    ///
    /// `jump_frame` runs 0, 1, 2, 3 on four passes; the fifth pass clears
    /// `jumping` (`Sys_players.cpp:144-185`;
    /// `docs/rendering/actors.md` §2.5). Jump draws walk sheet slot 1 with a
    /// -14 px lift on steps 0/2 and -22 px on step 1
    /// (`Gfx_global_sprites.cpp:726-869`).
    pub const fn player_jump_frame(self, started_at: u64) -> Option<u8> {
        action_step(self.passes_since(started_at))
    }

    /// Frame of an actor-bound spell effect (player or NPC) started at
    /// `started_at`, or `None` while not started/finished.
    ///
    /// Actor effects start with `effect_start` true and `effect_running`
    /// false; the first `Animate` pass turns them on and immediately advances
    /// `effect_frame` from 0 to 1. With `F` frames (`last_frame = F - 2`) and
    /// `L` loops the state machine displays `passes % F` for passes
    /// `1 .. L*F` and renders nothing at `passes == 0` or `passes >= L*F`
    /// (so the first displayed frame is 1 and `L*F - 1` passes are drawn).
    /// Source: `Sys_players.cpp:83-103,2577-2585`,
    /// `Sys_npcs.cpp:354-374,772-787`; `docs/rendering/effects.md` §3.3.
    pub const fn actor_effect_frame(
        self,
        started_at: u64,
        frame_count: u32,
        loop_count: u32,
    ) -> Option<u8> {
        if frame_count == 0 || loop_count == 0 {
            return None;
        }
        let passes = self.passes_since(started_at);
        let total = (frame_count as u64).saturating_mul(loop_count as u64);
        if passes == 0 || passes >= total {
            None
        } else {
            Some((passes % frame_count as u64) as u8)
        }
    }

    /// Frame of a map/tile spell effect created at `created_at`, or `None`
    /// once it has finished.
    ///
    /// A `MapEffect` is drawable at frame 0 immediately and increments
    /// `frame` on each `Animate` (`Sys_effect.cpp:13-26`,
    /// `Sys_effects.cpp:19-47`). For `F` frames and `L` loops it displays
    /// `passes % F` for passes `0 .. L*F` and finishes on pass `L*F`;
    /// `docs/rendering/effects.md` §3.3.
    pub const fn map_effect_frame(
        self,
        created_at: u64,
        frame_count: u32,
        loop_count: u32,
    ) -> Option<u8> {
        if frame_count == 0 || loop_count == 0 {
            return None;
        }
        let passes = self.passes_since(created_at);
        let total = (frame_count as u64).saturating_mul(loop_count as u64);
        if passes >= total {
            None
        } else {
            Some((passes % frame_count as u64) as u8)
        }
    }

    /// Actor spell effect frame using the magic mapper's timing for
    /// `effect_id` (`docs/rendering/effects.md` §3.3).
    pub fn actor_spell_effect_frame(self, started_at: u64, effect_id: u8) -> Option<u8> {
        match effect_timing(effect_id) {
            Some(timing) => {
                self.actor_effect_frame(started_at, timing.frames as u32, timing.loops as u32)
            }
            None => None,
        }
    }

    /// Frame helper using explicit tables.
    pub fn actor_spell_effect_frame_with(
        self,
        started_at: u64,
        tables: &eostudio_core::client_tables::ClientTables,
        effect_id: u8,
    ) -> Option<u8> {
        let timing = effect_timing_with(tables, effect_id)?;
        self.actor_effect_frame(
            started_at,
            u32::from(timing.frames),
            u32::from(timing.loops),
        )
    }

    /// Map/tile spell effect frame using the magic mapper's timing for
    /// `effect_id` (`docs/rendering/effects.md` §3.3).
    pub fn map_spell_effect_frame(self, created_at: u64, effect_id: u8) -> Option<u8> {
        match effect_timing(effect_id) {
            Some(timing) => {
                self.map_effect_frame(created_at, timing.frames as u32, timing.loops as u32)
            }
            None => None,
        }
    }

    /// Frame helper using explicit tables.
    pub fn map_spell_effect_frame_with(
        self,
        created_at: u64,
        tables: &eostudio_core::client_tables::ClientTables,
        effect_id: u8,
    ) -> Option<u8> {
        let timing = effect_timing_with(tables, effect_id)?;
        self.map_effect_frame(
            created_at,
            u32::from(timing.frames),
            u32::from(timing.loops),
        )
    }
}

/// Maps an action pass count to its visible step `0..=3`; passes 0 and 5+
/// are outside the four-frame action window.
const fn action_step(passes: u64) -> Option<u8> {
    match passes {
        1..=4 => Some((passes - 1) as u8),
        _ => None,
    }
}
