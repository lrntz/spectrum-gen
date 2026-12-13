//! Smooth orbit camera over the simulation domain.

use crate::params::DOMAIN_SIZE;
use serde::{Deserialize, Serialize};
use std::path::Path;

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
        Self::default_for(DOMAIN_SIZE)
    }
}

impl Camera {
    /// Default framing for a domain of the given edge length
    /// (issue #32): centred on the domain, same angles as legacy.
    pub fn default_for(domain: f32) -> Self {
        let h = domain * 0.5;
        Self {
            yaw: 0.7,
            pitch: 0.32,
            dist: domain * 1.38,
            target: [h, domain * 0.42, h],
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
    /// Domain edge length the framing/clamps are relative to
    /// (issue #32); set from `Params::domain()` at startup and on
    /// every domain change. Default-domain rigs behave as before.
    pub domain: f32,
}

impl CameraRig {
    /// Default-domain rig (tests + legacy framing). Production call
    /// sites use `with_domain` with the preset domain (issue #32).
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::with_domain(DOMAIN_SIZE)
    }

    pub fn with_domain(domain: f32) -> Self {
        let c = Camera::default_for(domain);
        Self {
            goal: c,
            current: c,
            ortho: false,
            domain,
        }
    }

    /// Adopt a new domain size (issue #32): remember it and re-clamp
    /// the goal against the new bounds. Does not move the camera to
    /// the new default framing (the goal may glide, but stays put).
    pub fn set_domain(&mut self, domain: f32) {
        self.domain = domain;
        clamp_goal(&mut self.goal, domain);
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
        clamp_goal(&mut self.goal, self.domain);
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
        self.goal = Camera::default_for(self.domain);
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

/// Clamp a camera into the ranges `update()` enforces every frame
/// (pitch avoids the looking-straight-down pole singularity). The
/// distance ceiling scales with the domain (issue #32) so the
/// default framing dist (1.38·domain) always fits; at the legacy
/// domain 8 the ceiling is the former 40.0 exactly.
pub(crate) fn clamp_goal(c: &mut Camera, domain: f32) {
    c.pitch = c.pitch.clamp(-1.35, 1.45);
    c.dist = c.dist.clamp(1.2, (5.0 * domain).max(40.0));
    let h = domain;
    c.target[0] = c.target[0].clamp(-h, 2.0 * h);
    c.target[1] = c.target[1].clamp(-1.0, h);
    c.target[2] = c.target[2].clamp(-h, 2.0 * h);
}

fn default_camera_version() -> u32 {
    1
}

/// A camera pose as a JSON file (issue #19 phase 2) — deliberately
/// NOT part of `Params`/presets (applying a preset never moves the
/// camera). Spherical fields are `Option` so a partial file only
/// overrides what it specifies (over the rig's current goal);
/// `eye`, when present, wins over the spherical fields (target still
/// applies as the eye pivot). Exported files are canonical:
/// spherical fields set, `eye` absent. Unknown future fields are
/// ignored on load (forward-compatible); missing fields default.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CameraFile {
    #[serde(default = "default_camera_version")]
    pub version: u32,
    #[serde(default)]
    pub target: Option<[f32; 3]>,
    #[serde(default)]
    pub azimuth_deg: Option<f32>,
    #[serde(default)]
    pub elevation_deg: Option<f32>,
    #[serde(default)]
    pub distance: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eye: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov_deg: Option<f32>,
    #[serde(default)]
    pub ortho: bool,
}

impl CameraFile {
    /// Snapshot the rig's CURRENT (rendered) pose + FOV. Current, not
    /// goal: exporting mid-glide must reproduce what is on screen.
    pub fn from_rig(rig: &CameraRig, fov_deg: f32) -> Self {
        let c = &rig.current;
        Self {
            version: 1,
            target: Some(c.target),
            azimuth_deg: Some(c.yaw.to_degrees()),
            elevation_deg: Some(c.pitch.to_degrees()),
            distance: Some(c.dist),
            eye: None,
            fov_deg: Some(fov_deg),
            ortho: rig.ortho,
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    /// Apply this pose onto `rig.goal` (+ ortho flag). Unspecified
    /// fields keep the goal's current values. With `wrap_yaw` (GUI),
    /// yaw is wrapped to the equivalent angle nearest the current
    /// goal yaw so the smoothing glide takes the short way round.
    /// The result is clamped like `update()` clamps every frame.
    pub fn apply_to_rig(&self, rig: &mut CameraRig, wrap_yaw: bool) {
        let mut cam = rig.goal;
        if let Some(t) = self.target {
            cam.target = t;
        }
        if let Some(eye) = self.eye {
            let (yaw, pitch, dist) = spherical_from_eye(eye, cam.target, cam.yaw);
            cam.yaw = yaw;
            cam.pitch = pitch;
            cam.dist = dist;
        } else {
            if let Some(a) = self.azimuth_deg {
                cam.yaw = a.to_radians();
            }
            if let Some(e) = self.elevation_deg {
                cam.pitch = e.to_radians();
            }
            if let Some(d) = self.distance {
                cam.dist = d;
            }
        }
        if wrap_yaw {
            cam.yaw = wrap_yaw_near(cam.yaw, rig.goal.yaw);
        }
        clamp_goal(&mut cam, rig.domain);
        rig.goal = cam;
        rig.ortho = self.ortho;
    }
}

/// Inverse of `eye_of`: eye position + target → (yaw, pitch, dist).
/// Degenerate cases (eye at target, eye overhead, non-finite) fall
/// back to `fallback_yaw` / pitch 0 — never NaN (clamp_goal bounds
/// the rest).
fn spherical_from_eye(eye: [f32; 3], target: [f32; 3], fallback_yaw: f32) -> (f32, f32, f32) {
    let off = [eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]];
    let dist = (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt();
    if dist.partial_cmp(&1e-6) != Some(std::cmp::Ordering::Greater) || !dist.is_finite() {
        return (fallback_yaw, 0.0, dist);
    }
    let pitch = (off[1] / dist).clamp(-1.0, 1.0).asin();
    let horiz = (off[0] * off[0] + off[2] * off[2]).sqrt();
    let yaw = if horiz < 1e-6 {
        fallback_yaw
    } else {
        off[0].atan2(off[2])
    };
    (yaw, pitch, dist)
}

/// Equivalent angle to `yaw` within π of `reference`.
fn wrap_yaw_near(yaw: f32, reference: f32) -> f32 {
    reference + (yaw - reference + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI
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

    fn file_from(rig: &CameraRig, fov: f32) -> CameraFile {
        CameraFile::from_rig(rig, fov)
    }

    #[test]
    fn camera_file_roundtrip_preserves_pose() {
        let mut rig = CameraRig::new();
        rig.goal.yaw = -1.2;
        rig.goal.pitch = 0.9;
        rig.goal.dist = 7.5;
        rig.goal.target = [3.0, 2.0, 5.0];
        rig.ortho = true;
        rig.snap();
        let file = file_from(&rig, 35.0);
        let text = serde_json::to_string_pretty(&file).unwrap();
        let back: CameraFile = serde_json::from_str(&text).unwrap();
        let mut rig2 = CameraRig::new();
        back.apply_to_rig(&mut rig2, false);
        assert!((rig2.goal.yaw - rig.goal.yaw).abs() < 1e-4);
        assert!((rig2.goal.pitch - rig.goal.pitch).abs() < 1e-4);
        assert!((rig2.goal.dist - rig.goal.dist).abs() < 1e-4);
        assert_eq!(rig2.goal.target, rig.goal.target);
        assert!(rig2.ortho);
        assert_eq!(back.fov_deg, Some(35.0));
        assert_eq!(back.version, 1);
        assert!(back.eye.is_none(), "exported files are canonical spherical");
    }

    #[test]
    fn camera_file_empty_and_partial_defaults() {
        let empty: CameraFile = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.version, 1);
        assert!(!empty.ortho && empty.eye.is_none() && empty.fov_deg.is_none());
        let mut rig = CameraRig::new();
        empty.apply_to_rig(&mut rig, false);
        assert_eq!(
            rig.goal.yaw,
            Camera::default().yaw,
            "empty file changes nothing"
        );
        // Partial: only azimuth specified — rest keep goal values.
        let partial: CameraFile = serde_json::from_str("{\"azimuth_deg\": 90.0}").unwrap();
        let mut rig2 = CameraRig::new();
        let (pitch0, dist0, target0) = (rig2.goal.pitch, rig2.goal.dist, rig2.goal.target);
        partial.apply_to_rig(&mut rig2, false);
        assert!((rig2.goal.yaw - 90f32.to_radians()).abs() < 1e-6);
        assert_eq!(rig2.goal.pitch, pitch0);
        assert_eq!(rig2.goal.dist, dist0);
        assert_eq!(rig2.goal.target, target0);
    }

    #[test]
    fn camera_file_eye_inverse_and_precedence() {
        let mut rig = CameraRig::new();
        rig.goal.yaw = 0.9;
        rig.goal.pitch = 0.5;
        rig.goal.dist = 9.0;
        rig.goal.target = [4.0, 3.0, 4.0];
        rig.snap();
        let eye = rig.eye();
        let mut file = CameraFile {
            version: 1,
            target: Some([4.0, 3.0, 4.0]),
            azimuth_deg: Some(0.0), // contradictory: eye must win
            elevation_deg: Some(0.0),
            distance: Some(1.0),
            eye: Some(eye),
            fov_deg: None,
            ortho: false,
        };
        let mut rig2 = CameraRig::new();
        file.apply_to_rig(&mut rig2, false);
        let eye2 = eye_of(&rig2.goal);
        for i in 0..3 {
            assert!((eye2[i] - eye[i]).abs() < 1e-4, "eye roundtrip[{i}]");
        }
        // Degenerate eyes: no NaN, clamped output.
        file.eye = Some([4.0, 3.0, 4.0]); // == target
        let mut rig3 = CameraRig::new();
        file.apply_to_rig(&mut rig3, false);
        assert!(
            rig3.goal.yaw.is_finite() && rig3.goal.pitch.is_finite() && rig3.goal.dist.is_finite()
        );
        assert!(rig3.goal.dist >= 1.2);
        file.eye = Some([4.0, 20.0, 4.0]); // directly overhead
        let mut rig4 = CameraRig::new();
        file.apply_to_rig(&mut rig4, false);
        assert!(rig4.goal.yaw.is_finite() && rig4.goal.pitch <= 1.45);
    }

    #[test]
    fn clamp_goal_and_wrap_yaw() {
        let mut c = Camera {
            yaw: 0.0,
            pitch: 10.0,
            dist: 0.1,
            target: [99.0, -99.0, 99.0],
        };
        clamp_goal(&mut c, DOMAIN_SIZE);
        assert_eq!(c.pitch, 1.45);
        assert_eq!(c.dist, 1.2);
        assert_eq!(c.target, [16.0, -1.0, 16.0]);
        let w = wrap_yaw_near(350f32.to_radians(), 0.0);
        assert!(
            (w - (-10f32).to_radians()).abs() < 1e-5,
            "350° near 0 → −10°"
        );
        let w2 = wrap_yaw_near((720.0 + 40.0f32).to_radians(), 0.0);
        assert!((w2 - 40f32.to_radians()).abs() < 1e-4);
        // GUI apply wraps against a many-turns goal.
        let mut rig = CameraRig::new();
        rig.goal.yaw = 3.0 * std::f32::consts::TAU + 0.3;
        let file: CameraFile = serde_json::from_str("{\"azimuth_deg\": 0.0}").unwrap();
        file.apply_to_rig(&mut rig, true);
        assert!(
            (rig.goal.yaw - 3.0 * std::f32::consts::TAU).abs() < 1e-4,
            "wrapped to nearest equivalent of goal yaw, got {}",
            rig.goal.yaw
        );
    }

    #[test]
    fn domain_aware_defaults_and_clamps() {
        // Default framing scales with the domain (issue #32).
        let c16 = Camera::default_for(16.0);
        assert_eq!(c16.target, [8.0, 16.0 * 0.42, 8.0]);
        assert!((c16.dist - 16.0 * 1.38).abs() < 1e-5);
        let legacy = Camera::default();
        let dflt = Camera::default_for(DOMAIN_SIZE);
        assert_eq!(
            (legacy.yaw, legacy.pitch, legacy.dist, legacy.target),
            (dflt.yaw, dflt.pitch, dflt.dist, dflt.target)
        );

        // Target bounds and the distance ceiling scale; at domain 8
        // the ceiling is the legacy 40.0.
        let mut c = Camera {
            yaw: 0.0,
            pitch: 0.0,
            dist: 100.0,
            target: [99.0, 99.0, -99.0],
        };
        clamp_goal(&mut c, 8.0);
        assert_eq!(c.dist, 40.0);
        let mut c = Camera {
            yaw: 0.0,
            pitch: 0.0,
            dist: 24.0,
            target: [99.0, 99.0, -99.0],
        };
        clamp_goal(&mut c, 16.0);
        assert_eq!(c.dist, 24.0, "24 fits under the scaled ceiling (80)");
        assert_eq!(c.target, [32.0, 16.0, -16.0]);

        // Rig adopts a domain and frames against it.
        let mut rig = CameraRig::with_domain(16.0);
        rig.goal.yaw = 0.0;
        rig.goal.pitch = 0.0;
        rig.frame_domain();
        assert_eq!(rig.goal.yaw, 0.7);
        assert_eq!(rig.goal.target, [8.0, 16.0 * 0.42, 8.0]);
        rig.set_domain(8.0);
        assert_eq!(rig.domain, 8.0);
        assert_eq!(rig.goal.target, [8.0, 16.0 * 0.42, 8.0], "still in bounds");
    }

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
