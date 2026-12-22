//! FHS: One finished picture of the 3D viewport without a window (spec `MCP-4`).
//!
//! The window draws its 3D viewport with [`ViewportRenderer`], a little in every frame: the
//! environment is computed in a thread, textures arrive one by one, the live maps of the hair
//! get one channel per frame, and a picture that stands still is refined frame by frame
//! (`refine.rs`, spec `3D-9`). A still is the picture at the end of all that. [`StillRenderer`]
//! makes the same calls on the same renderer in a loop until nothing is pending, and reads
//! the result back. There is no second render path and no second shader: what a still shows
//! is what the window shows once it has come to rest.
//!
//! - [`Direction`]: the named camera directions.
//! - [`Shot`]: camera and light rotation of one picture.
//! - [`StillSetup`]: what the picture takes from the project and from the program.
//! - [`compose`]: puts the picture on the background the caller wants.

use std::time::{Duration, Instant};

use fhs_core::Project;

use super::camera::OrbitCamera;
use super::environment::EnvironmentSource;
use super::refine::AntiAliasing;
use super::ViewportRenderer;
use crate::hair::mips::{linear_to_srgb, srgb_to_linear};
use crate::hair::{HairParams, HairView, LiveMapSettings};
use crate::strands::{GpuError, StrandSettings};
use crate::view::SceneView;

/// Smallest side of a still in pixels.
pub const MIN_SIDE: u32 = 16;
/// Largest side of a still in pixels. The viewport keeps about 60 bytes per pixel on the
/// graphics card (4x MSAA colour and depth, ID picture, normals, SSAO, the sum of the
/// refinement); 4096 x 4096 is about a gigabyte.
pub const MAX_SIDE: u32 = 4096;

/// How long the environment, the textures of the scene or the live maps may take before a
/// still gives up. They take fractions of a second; this only keeps a broken driver from
/// hanging a headless run for ever.
const WAIT_LIMIT: Duration = Duration::from_secs(120);

/// A camera direction by name. The scene is looked at along a world axis; the sample heads
/// look along +Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// The camera stands on +Z.
    Front,
    /// The camera stands on -Z.
    Back,
    /// The camera stands on -X.
    Left,
    /// The camera stands on +X.
    Right,
    /// From above, as steep as the camera of the viewport goes
    /// ([`OrbitCamera::PITCH_LIMIT`], 88.8 degrees), the front of the scene at the bottom.
    Top,
    /// The direction the viewport shows a freshly loaded scene from: from the front, turned
    /// to the side and looking down a little.
    ThreeQuarter,
}

impl Direction {
    pub const ALL: [Direction; 6] = [
        Direction::Front,
        Direction::Back,
        Direction::Left,
        Direction::Right,
        Direction::Top,
        Direction::ThreeQuarter,
    ];

    /// Yaw and pitch of [`OrbitCamera`] in radians.
    pub fn angles(self) -> (f32, f32) {
        use std::f32::consts::{FRAC_PI_2, PI};
        match self {
            Direction::Front => (0.0, 0.0),
            Direction::Back => (PI, 0.0),
            Direction::Left => (-FRAC_PI_2, 0.0),
            Direction::Right => (FRAC_PI_2, 0.0),
            Direction::Top => (0.0, OrbitCamera::PITCH_LIMIT),
            Direction::ThreeQuarter => {
                let fresh = OrbitCamera::default();
                (fresh.yaw, fresh.pitch)
            }
        }
    }
}

/// Camera and light of one picture.
#[derive(Debug, Clone, Copy)]
pub struct Shot {
    pub camera: OrbitCamera,
    /// Rotation of light rig and environment around the Y axis, in radians
    /// (`SceneView::light_yaw`).
    pub light_yaw: f32,
}

/// What a still takes from the project and from the program, the same things the window
/// hands to its renderer.
#[derive(Debug, Clone)]
pub struct StillSetup<'a> {
    /// Shading group per mesh, material ID per slot and the hair of every material ID.
    pub project: &'a Project,
    pub environment: EnvironmentSource,
    /// The hair controls (`scene.hair` of the project).
    pub hair: HairParams,
    /// What the hair cards show: the shaded hair or one channel of the live maps.
    pub hair_view: HairView,
    /// Settings of the strand renderer, the same as the UV work area and the bake use.
    pub strands: StrandSettings,
    /// How far a picture is refined: the levels of the viewport.
    pub anti_aliasing: AntiAliasing,
}

/// Why a still could not be rendered.
#[derive(Debug, thiserror::Error)]
pub enum StillError {
    #[error("there is no loaded scene to render")]
    NoScene,
    #[error("a picture of {width} x {height} pixels is not possible: each side must be between {min} and {max} pixels")]
    Size {
        width: u32,
        height: u32,
        min: u32,
        max: u32,
    },
    #[error("{what} did not finish within {seconds} seconds")]
    Timeout { what: &'static str, seconds: u64 },
    #[error(transparent)]
    Gpu(#[from] GpuError),
}

/// Renders stills of a scene with the renderer of the 3D viewport.
///
/// One instance can render any number of pictures; it keeps its pipelines, its environment
/// and its live maps between them. It needs a renderer of its own because size, camera and
/// refinement of a renderer belong to one picture: the window keeps showing its own.
pub struct StillRenderer {
    renderer: ViewportRenderer,
}

impl StillRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            renderer: ViewportRenderer::new(device, queue, EnvironmentSource::Builtin),
        }
    }

    /// The largest side a still can have on this device.
    pub fn max_side(&self) -> u32 {
        self.renderer
            .device()
            .limits()
            .max_texture_dimension_2d
            .min(MAX_SIDE)
    }

    /// Brings scene and renderer to what `setup` says and waits for everything the window
    /// would wait for over several frames: the environment, the textures of the scene and
    /// the live maps of the hair. Call it before [`StillRenderer::render`], again whenever
    /// the project or the settings changed.
    ///
    /// On the scene it sets the shading groups of the project and clears the selection (a
    /// selected mesh is tinted and outlined). Which meshes are hidden is left to the caller.
    pub fn prepare(
        &mut self,
        view: &mut SceneView,
        setup: &StillSetup<'_>,
    ) -> Result<(), StillError> {
        if !view.is_ready() {
            return Err(StillError::NoScene);
        }
        view.apply_project_shading(&setup.project.scene);
        view.selection.clear();
        view.hovered = None;

        self.renderer.set_environment(setup.environment.clone());
        let started = Instant::now();
        loop {
            self.renderer.poll_background(Some(view));
            if !self.renderer.work_pending() && !view.textures_pending() {
                break;
            }
            if started.elapsed() > WAIT_LIMIT {
                return Err(StillError::Timeout {
                    what: "loading the environment and the textures of the scene",
                    seconds: WAIT_LIMIT.as_secs(),
                });
            }
            std::thread::sleep(Duration::from_millis(2));
        }

        self.renderer.set_hair_params(setup.hair);
        self.renderer.set_hair_view(setup.hair_view);
        // The detail of the bake, as in the window; all six channels in one call, because
        // nobody waits for a frame here.
        self.renderer.set_hair_map_settings(LiveMapSettings {
            strands: setup.strands,
            channels_per_update: 6,
            ..LiveMapSettings::default()
        });
        let slots = view.hair_slots(setup.project);
        self.renderer.set_hair_slots(&slots);
        // Without a slot that shows a material ID there are no maps to make (and no thread
        // to start for them): hair meshes then show the placeholder, as in the window.
        if !slots.is_empty() {
            // The project may be another one than last time, whatever its revision says.
            self.renderer.invalidate_hair_maps();
            let started = Instant::now();
            loop {
                let before = self.renderer.hair_map_stats().channels_rendered;
                self.renderer.update_hair_maps(setup.project, 0);
                if !self.renderer.hair_maps_pending() {
                    break;
                }
                if started.elapsed() > WAIT_LIMIT {
                    return Err(StillError::Timeout {
                        what: "rendering the hair maps",
                        seconds: WAIT_LIMIT.as_secs(),
                    });
                }
                if self.renderer.hair_map_stats().channels_rendered == before {
                    // The thread that creates the live maps is not done yet.
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
        self.renderer.set_anti_aliasing(setup.anti_aliasing);
        self.renderer.hold_refinement(false);
        Ok(())
    }

    /// Renders one picture of `size` pixels and reads it back: 8 bit RGBA, sRGB-encoded and
    /// premultiplied, alpha 0 where nothing was drawn ([`compose`] makes an image file of
    /// it). The picture is refined as far as the level of the setup says, exactly as the
    /// viewport refines a picture that stands still. Sets camera and light of `view`.
    pub fn render(
        &mut self,
        view: &mut SceneView,
        shot: &Shot,
        size: [u32; 2],
    ) -> Result<Vec<u8>, StillError> {
        let max = self.max_side();
        if size.iter().any(|side| !(MIN_SIDE..=max).contains(side)) {
            return Err(StillError::Size {
                width: size[0],
                height: size[1],
                min: MIN_SIDE,
                max,
            });
        }
        view.camera = shot.camera;
        view.light_yaw = shot.light_yaw;
        self.renderer
            .render(view, size, None)
            .ok_or(StillError::NoScene)?;
        // Nothing changes from here on: every further call adds pictures, as in a viewport
        // that stands still. The count only guards against a renderer that never finishes.
        let mut calls = 0;
        while self.renderer.refining() && calls < 4 * AntiAliasing::High.samples() {
            self.renderer.render(view, size, None);
            calls += 1;
        }
        let (pixels, read) = self.renderer.read_output()?;
        debug_assert_eq!(read, size);
        Ok(pixels)
    }

    /// Number of pictures the last still was averaged from (1 = the plain frame).
    pub fn pictures(&self) -> u32 {
        self.renderer.refine_progress().0.max(1)
    }

    /// The environment that lights the pictures: the one asked for, or the one before it if
    /// that could not be loaded (then [`StillRenderer::take_notices`] says why).
    pub fn environment(&self) -> EnvironmentSource {
        self.renderer
            .environment_status()
            .shown
            .clone()
            .unwrap_or_default()
    }

    /// Messages of the renderer since the last call (an environment that failed to load).
    pub fn take_notices(&mut self) -> Vec<String> {
        self.renderer.take_notices()
    }

    /// The renderer itself, for tests that compare its picture with another one.
    pub fn renderer(&self) -> &ViewportRenderer {
        &self.renderer
    }
}

/// What lies behind the scene in the finished picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Backdrop {
    /// Nothing: the file has an alpha channel (plain, not premultiplied).
    Transparent,
    /// One colour (sRGB, 8 bit).
    Solid([u8; 3]),
    /// A gradient from the top to the bottom edge (sRGB, 8 bit), as the window paints one
    /// under its viewport.
    Gradient { top: [u8; 3], bottom: [u8; 3] },
}

/// Turns the picture of the viewport (what [`StillRenderer::render`] returns) into the
/// pixels of an image file with the given background.
///
/// A background is blended the way the window does it: the window draws the picture over
/// its gradient with the encoded values (`screen = picture + background * (1 - alpha)`), so
/// a still on [`Backdrop::Gradient`] has the pixels of the window. Without a background the
/// colour is divided by its coverage in linear light, which is where the renderer
/// multiplied it.
pub fn compose(pixels: &mut [u8], size: [u32; 2], backdrop: Backdrop) {
    let width = size[0].max(1) as usize;
    let height = size[1].max(1) as f32;
    for (row, line) in pixels.chunks_exact_mut(width * 4).enumerate() {
        let behind = match backdrop {
            Backdrop::Transparent => None,
            Backdrop::Solid(colour) => Some(colour.map(f32::from)),
            Backdrop::Gradient { top, bottom } => {
                // The colour at the centre of the pixel row.
                let t = (row as f32 + 0.5) / height;
                Some([0, 1, 2].map(|c| {
                    let (top, bottom) = (f32::from(top[c]), f32::from(bottom[c]));
                    top + (bottom - top) * t
                }))
            }
        };
        for pixel in line.chunks_exact_mut(4) {
            let alpha = f32::from(pixel[3]) / 255.0;
            match behind {
                Some(behind) => {
                    for (value, behind) in pixel[..3].iter_mut().zip(behind) {
                        let mixed = f32::from(*value) + behind * (1.0 - alpha);
                        *value = mixed.round().clamp(0.0, 255.0) as u8;
                    }
                    pixel[3] = 255;
                }
                None if pixel[3] > 0 && pixel[3] < 255 => {
                    for value in &mut pixel[..3] {
                        let linear = srgb_to_linear(f32::from(*value) / 255.0) / alpha;
                        *value = (linear_to_srgb(linear.clamp(0.0, 1.0)) * 255.0).round() as u8;
                    }
                }
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_named_directions_look_along_the_world_axes() {
        let eye = |direction: Direction| {
            let (yaw, pitch) = direction.angles();
            let camera = OrbitCamera {
                target: glam::Vec3::ZERO,
                yaw,
                pitch,
                distance: 1.0,
                ..OrbitCamera::default()
            };
            camera.eye()
        };
        let close = |a: glam::Vec3, b: glam::Vec3| (a - b).length() < 1e-5;
        assert!(close(eye(Direction::Front), glam::Vec3::Z));
        assert!(close(eye(Direction::Back), -glam::Vec3::Z));
        assert!(close(eye(Direction::Right), glam::Vec3::X));
        assert!(close(eye(Direction::Left), -glam::Vec3::X));
        // From above, the front of the scene towards the bottom of the picture.
        let top = eye(Direction::Top);
        assert!(
            top.y > 0.999 && top.z > 0.0 && top.x.abs() < 1e-6,
            "{top:?}"
        );
        // What a freshly loaded scene is shown from.
        let fresh = OrbitCamera::default();
        assert_eq!(Direction::ThreeQuarter.angles(), (fresh.yaw, fresh.pitch));
        assert_eq!(Direction::ALL.len(), 6);
    }

    #[test]
    fn compose_blends_like_the_window_and_keeps_opaque_pixels() {
        // Two rows of two pixels: opaque, half covered, empty, a quarter covered.
        let picture = [
            200, 100, 50, 255, 60, 40, 20, 128, //
            0, 0, 0, 0, 10, 10, 10, 64,
        ];
        let mut on_grey = picture;
        compose(&mut on_grey, [2, 2], Backdrop::Solid([100, 100, 100]));
        // Opaque: untouched. Half covered: picture + 100 * (1 - 128/255).
        assert_eq!(on_grey[..4], [200, 100, 50, 255]);
        assert_eq!(on_grey[4..8], [110, 90, 70, 255]);
        assert_eq!(on_grey[8..12], [100, 100, 100, 255]);
        assert_eq!(on_grey[12..16], [85, 85, 85, 255]);

        // The gradient takes its colour at the centre of each row: a quarter and three
        // quarters of the way from top to bottom.
        let mut on_gradient = picture;
        compose(
            &mut on_gradient,
            [2, 2],
            Backdrop::Gradient {
                top: [0, 0, 0],
                bottom: [200, 200, 200],
            },
        );
        assert_eq!(on_gradient[..4], [200, 100, 50, 255]);
        assert_eq!(on_gradient[8..12], [150, 150, 150, 255]);

        // Without a background the alpha stays and the colour loses its coverage in linear
        // light; opaque and empty pixels are untouched.
        let mut plain = picture;
        compose(&mut plain, [2, 2], Backdrop::Transparent);
        assert_eq!(plain[..4], [200, 100, 50, 255]);
        assert_eq!(plain[8..12], [0, 0, 0, 0]);
        assert_eq!(plain[7], 128);
        let expected = |value: u8, alpha: f32| {
            (linear_to_srgb(srgb_to_linear(f32::from(value) / 255.0) / alpha) * 255.0).round() as u8
        };
        assert_eq!(plain[4], expected(60, 128.0 / 255.0));
        assert!(plain[4] > 60);
    }
}
