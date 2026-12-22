//! FastHairStrand rendering on wgpu: scene import (FBX/glTF), textures, the PBR/IBL viewport
//! taken over from MeshInspector, the strand renderer and the bake.
//!
//! Must stay usable without a window (headless bake): no egui in this crate. The viewport
//! renderer takes a `wgpu::Device` and `wgpu::Queue` and hands out texture views.
//!
//! Most of the modules below were copied from MeshInspector (MIT, same author,
//! <https://github.com/UlrichThuemmler/MeshInspector>); every such file names its source
//! in the header.

#[cfg(feature = "strands")]
pub mod bake;
#[cfg(feature = "hair")]
pub mod hair;
pub mod hdri;
pub mod i18n;
pub mod render;
pub mod scene;
pub mod selection;
#[cfg(feature = "strands")]
pub mod strands;
pub mod texture;
pub mod view;
