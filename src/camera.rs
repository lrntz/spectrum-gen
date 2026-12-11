//! Smooth orbit camera over the simulation domain.

use crate::params::DOMAIN_SIZE;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// Azimuth (radians, 0 = looking towards -Z from +Z).
    pub yaw: f32,
    /// Elevation above the horizon (radians).
    pub pitch: f32,
    /// Distance from target.
    pub dist: f32,
    pub target: [f32; 3],
}

impl Default for Camera {
    fn default() -> Self {
        let h = DOMAIN_SIZE * 0.5;
        Self {
            yaw: 0.7,
            pitch: 0.32,
            dist: DOMAIN_SIZE * 1.38,
            target: [h, DOMAIN_SIZE * 0.42, h],
        }
    }
}

/// Smoothed camera actually used for rendering (goal + current state).
#[derive(Clone, Copy, Debug)]
pub struct CameraRig {
    pub goal: Camera,
    pub current: Camera,
    /// Orthographic projection (Blender numpad 5).  Instant toggle, no smoothing.
    pub ortho: bool,
}

impl CameraRig {
    pub fn new() -> Self {
        let c = Camera::default();
        Self {
            goal: c,
            current: c,
            ortho: false,
        }
    }

    pub fn snap(&mut self) {
        self.current = self.goal;
    }

    /// Exponential smoothing towards the goal; `dt` in seconds.
    pub fn update(&mut self, dt: f32) {
        let k = 1.0 - (-dt * 14.0).exp();
        self.current.yaw += (self.goal.yaw - self.current.yaw) * k;
        self.current.pitch += (self.goal.pitch - self.current.pitch) * k;
        self.current.dist += (self.goal.dist - self.current.dist) * k;
        for i in 0..3 {
            self.current.target[i] += (self.goal.target[i] - self.current.target[i]) * k;
        }
        self.goal.pitch = self.goal.pitch.clamp(-1.35, 1.45);
        self.goal.dist = self.goal.dist.clamp(1.2, 40.0);
        let h = DOMAIN_SIZE;
        self.goal.target[0] = self.goal.target[0].clamp(-h, 2.0 * h);
        self.goal.target[1] = self.goal.target[1].clamp(-1.0, h);
        self.goal.target[2] = self.goal.target[2].clamp(-h, 2.0 * h);
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        // Grab-style on both axes: drag right rotates the view right
        // (camera orbits left around the target) and drag down rotates
        // the view down (camera orbits up, pitch increases); dragging
        // up/left reverses.  Pan (below) is unaffected.
        self.goal.yaw -= dx * 0.005;
        self.goal.pitch += dy * 0.005;
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        // Shift+MMB / right-drag pan, inverted on both axes (grab-scene
        // style): the camera/target move opposite the drag on screen
        // (drag right -> view moves left, scene shifts right; drag
        // down -> view moves up; drag up -> view moves down).  Pure
        // screen-plane motion along right/up — never forwards/backwards.
        // NOTE: basis() returns (forward, right, up) — destructure carefully.
        let (_, right, up) = basis(&self.goal);
        let s = self.goal.dist * 0.0010;
        for i in 0..3 {
            self.goal.target[i] += (-dx * right[i] + dy * up[i]) * s;
        }
    }

    pub fn zoom(&mut self, factor: f32) {
        self.goal.dist *= factor;
    }

    pub fn frame_domain(&mut self) {
        self.goal = Camera::default();
    }

    /// Blender numpad views (Y-up domain analogue): front / right / top.
    pub fn view_front(&mut self) {
        self.goal.yaw = 0.0;
        self.goal.pitch = 0.0;
    }
    pub fn view_right(&mut self) {
        self.goal.yaw = std::f32::consts::FRAC_PI_2;
        self.goal.pitch = 0.0;
    }
    pub fn view_top(&mut self) {
        self.goal.pitch = 1.45;
    }
    pub fn view_opposite(&mut self) {
        self.goal.yaw += std::f32::consts::PI;
    }
    pub fn toggle_ortho(&mut self) {
        self.ortho = !self.ortho;
    }

    /// Snap goal yaw/pitch to the nearest axis-aligned angle when close
    /// (Blender view-gizmo behaviour): 90° steps for yaw, 0 for pitch.
    pub fn snap_angles(&mut self) {
        let step = std::f32::consts::FRAC_PI_2;
        let snapped_yaw = (self.goal.yaw / step).round() * step;
        if (self.goal.yaw - snapped_yaw).abs() < 0.12 {
            self.goal.yaw = snapped_yaw;
        }
        if self.goal.pitch.abs() < 0.12 {
            self.goal.pitch = 0.0;
        }
    }

    /// Blender-style zoom centred on a world point under the cursor:
    /// move the orbit target towards that point when zooming in (and
    /// away when zooming out) so the point stays roughly under the cursor.
    pub fn zoom_toward_point(&mut self, point: [f32; 3], factor: f32) {
        let k = if factor < 1.0 { 0.35 } else { -0.20 };
        for i in 0..3 {
            self.goal.target[i] += (point[i] - self.goal.target[i]) * k;
        }
        self.zoom(factor);
    }

    pub fn eye(&self) -> [f32; 3] {
        eye_of(&self.current)
    }

    /// (forward, right, up) for the current camera.
    pub fn basis(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        basis(&self.current)
    }
}

fn eye_of(c: &Camera) -> [f32; 3] {
    let cp = c.pitch.cos();
    let off = [
        cp * c.yaw.sin() * c.dist,
        c.pitch.sin() * c.dist,
        cp * c.yaw.cos() * c.dist,
    ];
    [
        c.target[0] + off[0],
        c.target[1] + off[1],
        c.target[2] + off[2],
    ]
}

fn basis(c: &Camera) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let eye = eye_of(c);
    let fwd = norm([
        c.target[0] - eye[0],
        c.target[1] - eye[1],
        c.target[2] - eye[2],
    ]);
    let right = norm(cross(fwd, [0.0, 1.0, 0.0]));
    let up = cross(right, fwd);
    (fwd, right, up)
}

pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-9);
    [a[0] / l, a[1] / l, a[2] / l]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_vertical_drag_down_raises_pitch() {
        // Inverted (grab-style) vertical orbit: drag down (dy > 0)
        // increases pitch so the camera orbits up; drag up reverses.
        let mut rig = CameraRig::new();
        let (yaw0, pitch0) = (rig.goal.yaw, rig.goal.pitch);
        rig.orbit(0.0, 70.0);
        assert!((rig.goal.pitch - (pitch0 + 0.35)).abs() < 1e-6);
        assert!((rig.goal.yaw - yaw0).abs() < 1e-6);
        rig.orbit(0.0, -70.0);
        assert!((rig.goal.pitch - pitch0).abs() < 1e-6);
        // Horizontal convention unchanged: drag right decreases yaw.
        rig.orbit(70.0, 0.0);
        assert!((rig.goal.yaw - (yaw0 - 0.35)).abs() < 1e-6);
        assert!((rig.goal.pitch - pitch0).abs() < 1e-6);
    }

    #[test]
    fn pan_both_axes_inverted_vs_drag() {
        // Inverted pan: drag right moves the target along -right,
        // drag down along +up (drag up/left reverse) — still pure
        // screen-plane motion (no forward component).
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let mut rig = CameraRig::new();
        let (fwd, right, up) = basis(&rig.goal);
        let t0 = rig.goal.target;
        let s = rig.goal.dist * 0.0010;
        let expect = |base: [f32; 3], v: [f32; 3], k: f32| {
            [base[0] + v[0] * k, base[1] + v[1] * k, base[2] + v[2] * k]
        };
        let close = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4);

        rig.pan(100.0, 0.0); // drag right -> -right
        assert!(close(rig.goal.target, expect(t0, right, -100.0 * s)));
        rig.pan(-100.0, 0.0); // drag left reverses
        assert!(close(rig.goal.target, t0));

        rig.pan(0.0, 100.0); // drag down -> +up
        assert!(close(rig.goal.target, expect(t0, up, 100.0 * s)));
        let moved = [
            rig.goal.target[0] - t0[0],
            rig.goal.target[1] - t0[1],
            rig.goal.target[2] - t0[2],
        ];
        assert!(dot(moved, fwd).abs() < 1e-4); // never forwards/backwards
        rig.pan(0.0, -100.0); // drag up reverses
        assert!(close(rig.goal.target, t0));
    }
}
