// Source: MeshInspector, src/input.rs (MIT, same author).
// Adapted for FastHairStrand: `Tab` is `SceneView`; the UV part moved to the UV editor
// (`crate::editor`), only `wheel_steps` is shared with it.

//! Maps mouse input in the 3D viewport to camera and light actions.
//!
//! | Input                 | Action               |
//! |-----------------------|----------------------|
//! | Wheel                 | Zoom                 |
//! | Ctrl + wheel          | Zoom speed           |
//! | Middle mouse button   | Pan                  |
//! | Alt + left button     | Orbit                |
//! | Alt + middle button   | Rotate the lighting  |
//! | Left button           | Select               |
//! | Ctrl + left button    | Toggle selection     |

use egui::{Event, MouseWheelUnit, PointerButton};
use fhs_render::view::SceneView;

#[derive(Default)]
pub struct ViewportInput {
    /// Left click without Alt and without a drag: the hovered mesh is selected, a click
    /// into empty space clears the selection.
    pub clicked: bool,
    /// The cursor is over the viewport and no button drags — then picking is worth it.
    pub hover_pos: Option<egui::Pos2>,
}

pub fn handle(
    ui: &egui::Ui,
    response: &egui::Response,
    scene: &mut SceneView,
    viewport_height: f32,
) -> ViewportInput {
    let mut result = ViewportInput::default();
    let alt = ui.input(|i| i.modifiers.alt);
    let delta = response.drag_delta();

    if response.dragged_by(PointerButton::Primary) && alt {
        scene.camera.orbit(delta.x, delta.y);
    }

    if response.dragged_by(PointerButton::Middle) {
        if alt {
            const LIGHT_SENSITIVITY: f32 = 0.01;
            scene.light_yaw += delta.x * LIGHT_SENSITIVITY;
        } else {
            scene.camera.pan(delta.x, delta.y, viewport_height);
        }
    }

    if response.clicked_by(PointerButton::Primary) && !alt {
        result.clicked = true;
    }

    if response.hovered() && !response.dragged() {
        result.hover_pos = response.hover_pos();
    }

    if response.hovered() {
        for (steps, command) in wheel_steps(ui) {
            if command {
                scene.camera.adjust_zoom_speed(steps);
            } else {
                scene.camera.zoom(steps);
            }
        }
    }

    result
}

/// Mouse wheel steps of this frame, each with "Ctrl held".
///
/// From the raw events rather than `smooth_scroll_delta`: egui interprets Ctrl+scroll as a
/// zoom gesture of its own and would remove it from the delta.
pub fn wheel_steps(ui: &egui::Ui) -> Vec<(f32, bool)> {
    ui.input(|i| {
        i.events
            .iter()
            .filter_map(|event| match event {
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } => {
                    let steps = match unit {
                        MouseWheelUnit::Line => delta.y,
                        // Touchpads deliver points; roughly normalise to lines.
                        MouseWheelUnit::Point => delta.y / 40.0,
                        MouseWheelUnit::Page => delta.y * 10.0,
                    };
                    Some((steps, modifiers.command))
                }
                _ => None,
            })
            .collect()
    })
}
