//! GPU rendering path (M4 R1b), behind the `gpu` cargo feature.
//!
//! The core types, clock and CPU reference rasteriser stay wasm-clean and
//! available without this feature. With `gpu`, this module adds:
//!
//! - [`Atlas`] / [`AtlasConfig`]: shelf-packed RGBA8 texture atlases with LRU
//!   eviction and oversize bitmaps in their own textures.
//! - [`SpriteRenderer`]: instanced sprite batching in strict scene order with
//!   the client's `Keyed`, `PixelKeyed`, `Alpha(a)` and `Half` blend modes.
//! - [`SceneViewport`]: a bevel `ViewportRenderer` drawing the latest scene.

pub mod atlas;
pub mod batch;
pub mod viewport;

pub use atlas::{
    Atlas, AtlasCache, AtlasConfig, AtlasEntry, AtlasInsertion, DEFAULT_MAX_BYTES,
    DEFAULT_PAGE_SIZE,
};
pub use batch::{PrepareStats, SpriteRenderer, TargetView};
pub use viewport::SceneViewport;

#[cfg(test)]
mod tests;
