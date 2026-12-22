//! FastHairStrand core: project model, JSON, geometry, strand generation, commands and undo.
//!
//! This crate knows neither wgpu nor egui, so the GUI, the headless mode and the MCP server
//! share the same code and everything here is testable with `cargo test`.
//! Reference behaviour: `mockup/index.html`.
//! Overview of the public API: `crates/core/README.md`.
//!
//! From a project file to vertex data:
//!
//! ```
//! use fhs_core::ribbon::{FLOATS_PER_VERTEX, VERTEX_LAYOUT};
//! use fhs_core::{Command, Editor, GeometryCache, Project, Quality};
//!
//! let project = Project::load("../../samples/LongHair_A.fhs.json")?;
//! let mut editor = Editor::new(project);
//! let mut cache = GeometryCache::new();
//!
//! // One entry per visible strand; geometry comes from the cache or is generated in parallel.
//! for draw in cache.draw_list(editor.project(), 0, Quality::Work) {
//!     let vertices: &[f32] = &draw.mesh.vertices; // layout: VERTEX_LAYOUT
//!     let indices: &[u32] = &draw.mesh.indices;
//!     let to_document = draw.local_to_doc.to_f32(); // matrix for the vertex shader
//!     let colour = draw.color.to_uniform(); // gradient parameters for the fragment shader
//!     assert_eq!(vertices.len() % FLOATS_PER_VERTEX, 0);
//!     assert_eq!(indices.len() % 3, 0);
//!     # let _ = (to_document, colour, VERTEX_LAYOUT);
//! }
//!
//! // Every change is a command; the editor keeps undo steps.
//! editor.apply(&Command::strand_set(&["n2"], "count", 300))?;
//! cache.draw_list(editor.project(), 0, Quality::Work);
//! assert_eq!(cache.last_rebuilt(), 1); // only the changed strand was generated again
//! editor.undo();
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]

pub mod clipboard;
pub mod color;
pub mod commands;
pub mod editor;
pub mod generate;
pub mod geom;
pub mod ids;
pub mod io;
pub mod model;
pub mod modifier;
pub mod naming;
pub mod pick;
pub mod presets;
pub mod ranges;
pub mod ribbon;
pub mod rng;
pub mod scene;
pub mod settings;
pub mod snap;
pub mod spline;

pub use clipboard::Clipboard;
pub use color::{DisplayChannel, StrandColor};
pub use commands::{Command, CommandError, Outcome, Props, SlotRef};
pub use editor::Editor;
pub use generate::{generate_strand, Quality, StrandContext, StrandGeometry};
pub use geom::{Affine2, BoxFrame, Edge, Vec2};
pub use io::{LoadInfo, ProjectError};
pub use model::*;
pub use presets::PresetLibrary;
pub use ribbon::{tessellate, RibbonMesh};
pub use scene::{GeometryCache, StrandDraw};
pub use settings::{Settings, SettingsKind};
