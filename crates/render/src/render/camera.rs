// Source: MeshInspector, src/render/camera.rs (MIT, same author).
// Copied for FastHairStrand; comments are kept in the original German so that later
// fixes stay easy to transfer. Changes against the original are marked with `FHS:`.

//! Orbit-Kamera: kreist um einen Zielpunkt, Abstand über Zoom, Ziel über Pan.

use std::sync::atomic::{AtomicU32, Ordering};

use glam::{Mat4, Vec3};

use crate::scene::Aabb;

/// Öffnungswinkel neuer Kameras in Grad (Bits eines `f32`, 0 = Standard 45°). Prozessweit,
/// damit auch ein Tab, dessen Import gerade fertig wird, mit der eingestellten Optik
/// framt — der Import weiß nichts von den Einstellungen.
static DEFAULT_FOV_DEGREES: AtomicU32 = AtomicU32::new(0);

/// Öffnungswinkel für alle künftig erzeugten Kameras (Einstellung „Sichtfeld").
pub fn set_default_fov(degrees: f32) {
    DEFAULT_FOV_DEGREES.store(degrees.to_bits(), Ordering::Relaxed);
}

fn default_fov_radians() -> f32 {
    match DEFAULT_FOV_DEGREES.load(Ordering::Relaxed) {
        0 => 45f32.to_radians(),
        bits => f32::from_bits(bits).to_radians(),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OrbitCamera {
    pub target: Vec3,
    /// Drehung um die Y-Achse, Radiant.
    pub yaw: f32,
    /// Neigung, Radiant. Wird knapp unter ±90° begrenzt, damit look_at nie degeneriert.
    pub pitch: f32,
    pub distance: f32,
    pub fov_y: f32,
    /// Multiplikator für die Zoom-Schrittweite, vom Nutzer per Ctrl+Scroll einstellbar.
    pub zoom_speed: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: -0.6,
            pitch: 0.35,
            distance: 4.0,
            fov_y: default_fov_radians(),
            zoom_speed: 1.0,
        }
    }
}

impl OrbitCamera {
    /// FHS: öffentlich, damit ein Bild ohne Fenster (`still.rs`) dieselbe Grenze kennt.
    pub const PITCH_LIMIT: f32 = 1.55;
    const MIN_DISTANCE: f32 = 1e-4;
    const MAX_DISTANCE: f32 = 1e6;

    /// FHS: Die Orbit-Kamera, die bei `eye` steht und auf `target` schaut (für
    /// `render_3d` mit `eye` und `target`). `None`, wenn die beiden Punkte zusammenfallen
    /// oder keine endlichen Zahlen sind. Die Kamera kennt keine Rollbewegung, und ihre
    /// Neigung endet bei [`Self::PITCH_LIMIT`]: Ein Blick fast senkrecht von oben oder unten
    /// wird dorthin gezogen, [`Self::eye`] sagt dann, wo sie wirklich steht.
    pub fn looking_at(eye: Vec3, target: Vec3, fov_y: f32) -> Option<Self> {
        let offset = eye - target;
        let distance = offset.length();
        if !eye.is_finite() || !target.is_finite() || !distance.is_finite() || distance <= 0.0 {
            return None;
        }
        let direction = offset / distance;
        // Senkrecht über oder unter dem Ziel gibt es keine Gierrichtung: 0.
        let yaw = if direction.x.abs() < 1e-6 && direction.z.abs() < 1e-6 {
            0.0
        } else {
            direction.x.atan2(direction.z)
        };
        Some(Self {
            target,
            yaw,
            pitch: direction
                .y
                .clamp(-1.0, 1.0)
                .asin()
                .clamp(-Self::PITCH_LIMIT, Self::PITCH_LIMIT),
            distance: distance.clamp(Self::MIN_DISTANCE, Self::MAX_DISTANCE),
            fov_y,
            zoom_speed: 1.0,
        })
    }

    /// FHS: Wie weit das Einpassen das Bild füllt (`3D-10`): Der äußerste Punkt liegt bei
    /// diesem Anteil der halben Bildbreite oder -höhe, es bleiben also 5 % Rand je Seite an
    /// der Seite, die begrenzt. Das ist viel näher dran als die Kugel um die Szene: Das
    /// Bild soll 90 % der Höhe des Viewports füllen.
    pub const FRAME_FILL: f32 = 0.9;

    /// FHS: **Die eine Regel des Einpassens** (`3D-10`): die Taste F, das erste Bild einer
    /// geladenen Szene und `frame` von `render_3d` (`SceneView::frame`, `shot_for`). Passt die
    /// Punkte dicht ins Bild ([`Self::FRAME_FILL`]), aus der Richtung, in der die Kamera
    /// steht.
    pub fn frame_points(&mut self, points: &[Vec3], aspect: f32) {
        self.fit_points(points, aspect, Self::FRAME_FILL);
    }

    /// FHS: Passt die Punkte **dicht** ins Bild, aus der Richtung, in der die Kamera steht.
    /// `focus_in` passt die umschließende Kugel ein und lässt bei einem Kopf viel Luft; hier
    /// zählen die Punkte selbst: Die Kamera rückt so nah, dass der äußerste Punkt bei `fill`
    /// der halben Bildbreite oder -höhe liegt (0,9 = 5 % Rand je Seite), und ihr Ziel
    /// wandert, bis das Bild der Punkte mittig sitzt. Das gilt für diese Blickrichtung: Wer
    /// die Kamera danach dreht, kann Teile aus dem Bild drehen (die Kugel passte von überall).
    /// Ohne Punkte bleibt die Kamera, wie sie ist.
    pub fn fit_points(&mut self, points: &[Vec3], aspect: f32, fill: f32) {
        if points.is_empty() {
            return;
        }
        let (toward, right, up) = (self.direction(), self.right(), self.up());
        let fill = fill.clamp(0.05, 1.0);
        let tan_y = (self.fov_y * 0.5).tan() * fill;
        let tan_x = (self.fov_y * 0.5).tan() * aspect.max(1e-3) * fill;
        // Abstand, bei dem alle Punkte im Bild liegen, wenn die Kamera auf `target` schaut:
        // Ein Punkt mit Tiefe z vor dem Ziel und Versatz x braucht |x| <= (d - z) * tan.
        let distance_for = |target: Vec3| {
            points.iter().fold(Self::MIN_DISTANCE, |distance, point| {
                let q = *point - target;
                let depth = q.dot(toward);
                distance
                    .max(depth + q.dot(right).abs() / tan_x)
                    .max(depth + q.dot(up).abs() / tan_y)
            })
        };
        let bounds = points.iter().fold(Aabb::EMPTY, |b, p| b.including(*p));
        let mut target = bounds.center();
        // Die Perspektive verschiebt die Mitte des Bildes gegen die Mitte der Punkte; ein
        // paar Schritte bringen sie zusammen.
        for _ in 0..8 {
            let distance = distance_for(target);
            let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
            for point in points {
                let q = *point - target;
                let depth = (distance - q.dot(toward)).max(1e-6);
                for (axis, offset) in [q.dot(right) / depth, q.dot(up) / depth]
                    .into_iter()
                    .enumerate()
                {
                    low[axis] = low[axis].min(offset);
                    high[axis] = high[axis].max(offset);
                }
            }
            let centre = [(low[0] + high[0]) * 0.5, (low[1] + high[1]) * 0.5];
            if centre[0].abs() < 1e-4 * tan_x && centre[1].abs() < 1e-4 * tan_y {
                break;
            }
            target += (right * centre[0] + up * centre[1]) * distance;
        }
        self.target = target;
        self.distance = distance_for(target).clamp(Self::MIN_DISTANCE, Self::MAX_DISTANCE);
    }

    /// FHS: Dreht die Kamera um ihr Ziel, in Radiant; die Neigung bleibt in ihren Grenzen.
    pub fn turn(&mut self, yaw: f32, pitch: f32) {
        self.yaw += yaw;
        self.pitch = (self.pitch + pitch).clamp(-Self::PITCH_LIMIT, Self::PITCH_LIMIT);
    }

    /// FHS: Abstand zum Ziel mal `factor` (0,5 = halb so weit), in den Grenzen der Kamera.
    pub fn scale_distance(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(Self::MIN_DISTANCE, Self::MAX_DISTANCE);
    }

    /// Neue Kamera in Standardblickrichtung, die die Bounding-Box vollständig zeigt.
    pub fn framing(bounds: &Aabb) -> Self {
        let mut cam = Self::default();
        cam.focus(bounds);
        cam
    }

    /// Framt die Bounding-Box, behält aber Blickrichtung und Zoom-Geschwindigkeit
    /// bei — das ist der Hotkey F.
    pub fn focus(&mut self, bounds: &Aabb) {
        self.focus_in(bounds, 1.0);
    }

    /// FHS: wie `focus`, aber für einen Viewport mit dem Seitenverhältnis `aspect`
    /// (Breite / Höhe). Im Split ist der 3D-Viewport oft hochformatig; dann ist der
    /// horizontale Öffnungswinkel der kleinere und entscheidet über den Abstand.
    pub fn focus_in(&mut self, bounds: &Aabb, aspect: f32) {
        // Die umschließende Kugel muss in den kleineren Öffnungswinkel passen,
        // mit etwas Luft zum Rand.
        let half_vertical = self.fov_y * 0.5;
        let half_horizontal = (half_vertical.tan() * aspect.max(1e-3)).atan();
        let distance = bounds.radius() / half_vertical.min(half_horizontal).sin() * 1.1;
        self.target = bounds.center();
        self.distance = distance.clamp(Self::MIN_DISTANCE, Self::MAX_DISTANCE);
    }

    fn direction(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(cos_pitch * sin_yaw, sin_pitch, cos_pitch * cos_yaw)
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.direction() * self.distance
    }

    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(self.eye(), self.target, Vec3::Y)
    }

    pub fn projection(&self, aspect: f32) -> Mat4 {
        // Near/Far relativ zum Abstand, damit sowohl ein 2 cm großes Schmuckstück
        // als auch ein 200 m langes Gebäude ohne Z-Fighting dargestellt werden.
        let near = (self.distance * 0.01).max(1e-3);
        let far = self.distance * 100.0;
        glam::camera::rh::proj::directx::perspective(self.fov_y, aspect.max(1e-3), near, far)
    }

    pub fn right(&self) -> Vec3 {
        Vec3::Y.cross(self.direction()).normalize_or_zero()
    }

    pub fn up(&self) -> Vec3 {
        self.direction().cross(self.right()).normalize_or_zero()
    }

    /// Die Weltachsen X, Y, Z, wie der Bildschirm sie zeigt: je Achse
    /// `[nach rechts, nach unten, zum Betrachter]`. Für das Achsen-Gizmo; die Perspektive
    /// spielt dort keine Rolle, nur die Drehung der Kamera.
    pub fn screen_axes(&self) -> [[f32; 3]; 3] {
        let (right, up, toward) = (self.right(), self.up(), self.direction());
        [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| [axis.dot(right), -axis.dot(up), axis.dot(toward)])
    }

    /// Drag in Bildschirm-Punkten. Ziehen nach rechts dreht die Szene nach rechts.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        const SENSITIVITY: f32 = 0.008;
        self.yaw -= dx * SENSITIVITY;
        self.pitch = (self.pitch + dy * SENSITIVITY).clamp(-Self::PITCH_LIMIT, Self::PITCH_LIMIT);
    }

    /// Drag in Bildschirm-Punkten. Die Szene folgt dem Mauszeiger 1:1 in der Zielebene.
    pub fn pan(&mut self, dx: f32, dy: f32, viewport_height: f32) {
        let world_per_point =
            2.0 * self.distance * (self.fov_y * 0.5).tan() / viewport_height.max(1.0);
        self.target -= self.right() * dx * world_per_point;
        self.target += self.up() * dy * world_per_point;
    }

    /// Scroll-Schritte, positiv = heranzoomen.
    pub fn zoom(&mut self, steps: f32) {
        let factor = (1.0 + 0.12 * self.zoom_speed).powf(-steps);
        self.distance = (self.distance * factor).clamp(Self::MIN_DISTANCE, Self::MAX_DISTANCE);
    }

    pub fn adjust_zoom_speed(&mut self, steps: f32) {
        self.zoom_speed = (self.zoom_speed * 1.25f32.powf(steps)).clamp(0.1, 10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_axes_follow_the_camera() {
        // Von vorn (Kamera auf +Z, Blick nach −Z): X nach rechts, Y nach oben, Z zum Betrachter.
        let mut camera = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            ..OrbitCamera::default()
        };
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        let [x, y, z] = camera.screen_axes();
        assert!(close(x, [1.0, 0.0, 0.0]), "{x:?}");
        assert!(close(y, [0.0, -1.0, 0.0]), "{y:?}");
        assert!(close(z, [0.0, 0.0, 1.0]), "{z:?}");

        // Kamera auf +X: Z zeigt nach links, X zum Betrachter, Y bleibt oben.
        camera.yaw = std::f32::consts::FRAC_PI_2;
        let [x, y, z] = camera.screen_axes();
        assert!(close(x, [0.0, 0.0, 1.0]), "{x:?}");
        assert!(close(y, [0.0, -1.0, 0.0]), "{y:?}");
        assert!(close(z, [-1.0, 0.0, 0.0]), "{z:?}");

        // FHS: Im Hochformat rückt die Kamera weiter weg, im Querformat bleibt es bei `focus`.
        let bounds = Aabb {
            min: Vec3::splat(-1.0),
            max: Vec3::splat(1.0),
        };
        let mut wide = OrbitCamera::default();
        wide.focus(&bounds);
        let mut landscape = OrbitCamera::default();
        landscape.focus_in(&bounds, 2.0);
        let mut portrait = OrbitCamera::default();
        portrait.focus_in(&bounds, 0.5);
        assert_eq!(wide.distance, landscape.distance);
        assert!(portrait.distance > wide.distance * 1.5);

        // FHS: `looking_at` steht dort, wo man es hinstellt, und schaut auf das Ziel.
        let (eye, target) = (Vec3::new(3.0, 2.0, -5.0), Vec3::new(0.5, 1.0, 0.25));
        let placed = OrbitCamera::looking_at(eye, target, 0.5).expect("two different points");
        assert!((placed.eye() - eye).length() < 1e-4, "{:?}", placed.eye());
        assert_eq!(placed.target, target);
        assert_eq!(placed.fov_y, 0.5);
        // Von vorn ist Gier 0, von +X ist sie 90°.
        let front = OrbitCamera::looking_at(Vec3::Z, Vec3::ZERO, 0.5).expect("front");
        assert!(front.yaw.abs() < 1e-6 && front.pitch.abs() < 1e-6);
        let side = OrbitCamera::looking_at(Vec3::X, Vec3::ZERO, 0.5).expect("side");
        assert!((side.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // Senkrecht von oben: an die Grenze gezogen, die View-Matrix bleibt endlich.
        let above = OrbitCamera::looking_at(Vec3::Y * 4.0, Vec3::ZERO, 0.5).expect("above");
        assert_eq!(above.pitch, OrbitCamera::PITCH_LIMIT);
        assert!(above.view().is_finite());
        assert!((above.distance - 4.0).abs() < 1e-5);
        // Kein Abstand, keine Kamera.
        assert!(OrbitCamera::looking_at(target, target, 0.5).is_none());
        assert!(OrbitCamera::looking_at(Vec3::splat(f32::NAN), target, 0.5).is_none());
        let mut turned = front;
        turned.turn(0.25, 9.0);
        assert_eq!(turned.yaw, 0.25);
        assert_eq!(turned.pitch, OrbitCamera::PITCH_LIMIT);
        turned.scale_distance(0.5);
        assert!((turned.distance - 0.5).abs() < 1e-6);

        // FHS: `fit_points` füllt das Bild: Jeder Punkt liegt im Bild, der äußerste bei 90 %
        // der halben Breite oder Höhe, links und rechts wie oben und unten gleich weit vom
        // Rand, und die Kamera steht näher als nach `focus_in`.
        let tall: Vec<Vec3> = [-0.3f32, 0.3]
            .into_iter()
            .flat_map(|x| [0.0f32, 2.0].map(move |y| (x, y)))
            .flat_map(|(x, y)| [-0.2f32, 0.5].map(move |z| Vec3::new(x, y, z)))
            .collect();
        let tall_bounds = tall.iter().fold(Aabb::EMPTY, |b, p| b.including(*p));
        for (yaw, pitch, aspect) in [
            (0.0f32, 0.0f32, 1.6f32),
            (-0.6, 0.35, 1.6),
            (2.0, -0.5, 0.5),
        ] {
            let mut fitted = OrbitCamera {
                yaw,
                pitch,
                ..OrbitCamera::default()
            };
            let mut loose = fitted;
            fitted.fit_points(&tall, aspect, 0.9);
            loose.focus_in(&tall_bounds, aspect);
            assert!(fitted.distance < loose.distance, "{yaw} {pitch}");
            assert_eq!((fitted.yaw, fitted.pitch), (yaw, pitch));
            let view_proj = fitted.projection(aspect) * fitted.view();
            let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
            for point in &tall {
                let clip = view_proj * point.extend(1.0);
                assert!(clip.w > 0.0);
                for (axis, value) in [clip.x / clip.w, clip.y / clip.w].into_iter().enumerate() {
                    low[axis] = low[axis].min(value);
                    high[axis] = high[axis].max(value);
                }
            }
            let reach = high[0].max(high[1]).max(-low[0]).max(-low[1]);
            assert!(
                (reach - 0.9).abs() < 2e-3,
                "{yaw} {pitch}: {low:?} {high:?}"
            );
            for axis in 0..2 {
                assert!(
                    (low[axis] + high[axis]).abs() < 2e-3,
                    "{yaw} {pitch}: {low:?} {high:?}"
                );
            }
        }
        let mut untouched = OrbitCamera::default();
        untouched.fit_points(&[], 1.0, 0.9);
        assert_eq!(untouched.distance, OrbitCamera::default().distance);

        // Dieselbe Abbildung wie die View-Matrix: rechts und oben stimmen mit ihr überein.
        let camera = OrbitCamera::default();
        let view = camera.view();
        for (axis, on_screen) in [Vec3::X, Vec3::Y, Vec3::Z]
            .into_iter()
            .zip(camera.screen_axes())
        {
            let v = view.transform_vector3(axis);
            assert!(close(on_screen, [v.x, -v.y, v.z]), "{axis:?}");
        }
    }
}
