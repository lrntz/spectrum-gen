//! All user-tweakable simulation / render parameters and presets.
//!
//! `Params` is the single source of truth: it is serialized to preset JSON,
//! edited by the egui inspector, and packed into GPU uniform buffers by
//! `engine.rs`.  Keep field names stable — preset files depend on them.

use serde::{Deserialize, Serialize};

/// Default edge length of the cubic simulation domain in world units.
/// The floor is the `y = 0` face; flames rise towards `y = domain_size`.
/// Per-preset resizable since issue #32 (`Params::domain_size`); this
/// const remains the default that legacy preset JSONs load as.
pub const DOMAIN_SIZE: f32 = 8.0;
/// Resizable-domain limits (issue #32), enforced in `Params::clamp()`
/// and by the GUI slider range.
pub const DOMAIN_MIN: f32 = 2.0;
pub const DOMAIN_MAX: f32 = 32.0;
/// Maximum emitters the GPU shaders accept.
pub const MAX_EMITTERS: usize = 4;
/// Maximum force objects the GPU shaders accept (issue #9).
pub const MAX_FORCES: usize = 8;
/// Maximum analytic colliders the GPU shaders accept (issue #10).
pub const MAX_COLLIDERS: usize = 4;
/// Maximum point lights the render shaders accept (issue #15 phase 2).
pub const MAX_POINT_LIGHTS: usize = 4;
/// Maximum explosions the GPU shaders accept (issue #35).
pub const MAX_EXPLOSIONS: usize = 2;
/// Maximum path keys per emitter (issue #8).
pub const MAX_PATH_KEYS: usize = 64;
/// Maximum keyframe tracks per preset (issue #12).
pub const MAX_TRACKS: usize = 64;
/// Maximum keys per keyframe track (issue #12).
pub const MAX_TRACK_KEYS: usize = 256;

/// Per-face domain boundary mode (issue #10). `Wall` is the legacy
/// behaviour for every face (soft damping + Neumann pressure +
/// clamped sampling — stock shaders, bit-identical). `Reflect` and
/// `Open` engage the gated variant pass set in `boundary.wgsl`
/// (ghost-texel divergence, Dirichlet pressure for Open, mirror-fold
/// advection for Reflect, scalar sponge at Open faces).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DomainFace {
    #[default]
    Wall,
    Open,
    Reflect,
}

impl DomainFace {
    pub const ALL: [DomainFace; 3] = [DomainFace::Wall, DomainFace::Open, DomainFace::Reflect];

    pub fn code(self) -> f32 {
        match self {
            DomainFace::Wall => 0.0,
            DomainFace::Open => 1.0,
            DomainFace::Reflect => 2.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DomainFace::Wall => "Wall",
            DomainFace::Open => "Open",
            DomainFace::Reflect => "Reflect",
        }
    }
}

fn default_domain_faces() -> [DomainFace; 6] {
    [DomainFace::Wall; 6]
}

fn all_faces_wall(faces: &[DomainFace; 6]) -> bool {
    faces.iter().all(|f| *f == DomainFace::Wall)
}

/// Playback loop behaviour when `Params.loop_frames > 0` (issue #11).
/// `Repeat` is the legacy hard reset; `Seamless` crossfades the last
/// `loop_blend_frames` frames into the saved loop-start state so the
/// last -> first frame transition is continuous.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoopMode {
    #[default]
    Repeat,
    Seamless,
}

impl LoopMode {
    pub const ALL: [LoopMode; 2] = [LoopMode::Repeat, LoopMode::Seamless];

    pub fn label(self) -> &'static str {
        match self {
            LoopMode::Repeat => "Repeat (hard restart)",
            LoopMode::Seamless => "Seamless (crossfade)",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "repeat" => Some(LoopMode::Repeat),
            "seamless" => Some(LoopMode::Seamless),
            _ => None,
        }
    }
}

/// One key in an emitter animation path (issue #8): the emitter centre
/// is `position` at timeline frame `frame`. Positions are absolute
/// world units (same convention as `Emitter.position`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathKey {
    pub frame: u32,
    pub position: [f32; 3],
}

/// Interpolation for a keyframe segment (issue #12). The mode on the
/// **left** key controls the segment to the next key. `Constant` holds
/// until the next key; `Smooth` is a smoothstep ease.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyInterp {
    #[default]
    Linear,
    Constant,
    Smooth,
}

impl KeyInterp {
    pub const ALL: [KeyInterp; 3] = [KeyInterp::Linear, KeyInterp::Constant, KeyInterp::Smooth];

    pub fn label(self) -> &'static str {
        match self {
            KeyInterp::Linear => "Linear",
            KeyInterp::Constant => "Constant",
            KeyInterp::Smooth => "Smooth",
        }
    }
}

/// A single scalar keyframe (issue #12).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub frame: u32,
    pub value: f32,
    #[serde(default)]
    pub interp: KeyInterp,
}

/// Per-field scalar animation track (issue #12). `field` uses stable
/// names (`flame_intensity`, `wind.x`, `emitter0.rate`, ...); see
/// `Params::animatable_fields()`. Unknown fields are ignored on
/// evaluation so newer presets still load in older builds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamTrack {
    pub field: String,
    #[serde(default)]
    pub keys: Vec<Keyframe>,
}

fn default_point_color() -> [f32; 3] {
    [1.0, 0.75, 0.45]
}

fn default_point_intensity() -> f32 {
    2.0
}

fn default_point_range() -> f32 {
    8.0
}

fn default_collider_radius() -> f32 {
    1.0
}

fn default_collider_size() -> [f32; 3] {
    [2.0, 2.0, 2.0]
}

fn default_friction() -> f32 {
    0.5
}

/// Collider kind (issue #10), serialized lowercase like the other
/// enums. `Sphere` is the default for hand-edited/legacy JSON.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColliderKind {
    #[default]
    Sphere,
    Box,
    Plane,
}

impl ColliderKind {
    pub const ALL: [ColliderKind; 3] =
        [ColliderKind::Sphere, ColliderKind::Box, ColliderKind::Plane];

    /// Numeric code packed into the sim uniform (sim_common.wgsl).
    pub fn code(self) -> f32 {
        match self {
            ColliderKind::Sphere => 0.0,
            ColliderKind::Box => 1.0,
            ColliderKind::Plane => 2.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ColliderKind::Sphere => "Sphere",
            ColliderKind::Box => "Box",
            ColliderKind::Plane => "Plane",
        }
    }
}

/// An analytic solid the flow cannot penetrate (issue #10), enforced
/// as an SDF in the forces and advect passes; scalars inside are
/// killed each substep. With `subtract_smoke`/`subtract_flame`
/// (issue #33) the collider instead becomes a non-solid absorber:
/// flow passes through and flagged channels are removed in a 2-cell
/// contact band around the surface. `Plane` is an infinite half-space: the solid
/// is the side opposite `normal` (a ceiling at y=6 needs normal
/// [0,-1,0]). Shape-conditional fields are ignored by other kinds
/// (like `Emitter.height`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Collider {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(rename = "type", default)]
    pub kind: ColliderKind,
    /// World-space centre (plane: a point on the plane).
    pub position: [f32; 3],
    /// Sphere only: radius in world units.
    #[serde(default = "default_collider_radius")]
    pub radius: f32,
    /// Box only: FULL extents in world units (packed halved).
    #[serde(default = "default_collider_size")]
    pub size: [f32; 3],
    /// Plane only: outward normal (raw, normalized at pack time).
    #[serde(default = "default_y_axis")]
    pub normal: [f32; 3],
    /// Tangential damping at the surface: 0 = slippery (only the
    /// into-solid velocity component is removed), 1 = sticky.
    #[serde(default = "default_friction")]
    pub friction: f32,
    /// Subtractive collider (issue #33): smoke density reaching the
    /// contact band (surface ± 2 cells) is removed entirely. Flame
    /// (fuel + temperature) is unaffected and keeps burning.
    /// Setting either flag makes the collider NON-SOLID: the flow
    /// passes through instead of deflecting, flagged channels
    /// disappear on contact, and unflagged channels also pass
    /// through untouched (one shared velocity field — solidity
    /// cannot be per-channel; overlap a separate plain collider if
    /// a solid boundary is needed alongside).
    #[serde(default)]
    pub subtract_smoke: bool,
    /// Subtractive collider (issue #33): flame reaching the contact
    /// band is removed entirely — fuel and temperature are both
    /// zeroed, so nothing reignites downstream; smoke passes on cold.
    /// See `subtract_smoke` for the non-solid pass-through semantics.
    #[serde(default)]
    pub subtract_flame: bool,
}

impl Default for Collider {
    fn default() -> Self {
        Self {
            enabled: true,
            kind: ColliderKind::Sphere,
            position: [DOMAIN_SIZE * 0.5, 4.0, DOMAIN_SIZE * 0.5],
            radius: default_collider_radius(),
            size: default_collider_size(),
            normal: default_y_axis(),
            friction: default_friction(),
            subtract_smoke: false,
            subtract_flame: false,
        }
    }
}

/// A point light shading smoke by distance-attenuated phase
/// scattering (issue #15 phase 2). No shadow march in v1 (light
/// leaks through dense smoke — documented; the sun still marches).
/// Fields carry serde defaults so partial `--set` objects load.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PointLight {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// World position; may sit outside the domain.
    pub position: [f32; 3],
    /// Linear RGB tint.
    #[serde(default = "default_point_color")]
    pub color: [f32; 3],
    /// Brightness on the same scale as `sun_light` (~1.1 default sun).
    #[serde(default = "default_point_intensity")]
    pub intensity: f32,
    /// Attenuation cutoff radius in world units ((1 - d/range)^2).
    #[serde(default = "default_point_range")]
    pub range: f32,
}

impl Default for PointLight {
    fn default() -> Self {
        Self {
            enabled: true,
            position: [6.0, 3.0, 2.0],
            color: default_point_color(),
            intensity: default_point_intensity(),
            range: default_point_range(),
        }
    }
}

impl PointLight {
    pub fn new(position: [f32; 3], color: [f32; 3], intensity: f32, range: f32) -> Self {
        Self {
            enabled: true,
            position,
            color,
            intensity,
            range,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_y_axis() -> [f32; 3] {
    [0.0, 1.0, 0.0]
}

/// Force-object kind (issue #9), serialized lowercase like emitters'
/// shapes. `Point` falls back for legacy/hand-edited JSON.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ForceKind {
    #[default]
    Point,
    Vortex,
    Line,
}

impl ForceKind {
    pub const ALL: [ForceKind; 3] = [ForceKind::Point, ForceKind::Vortex, ForceKind::Line];

    /// Numeric code packed into the sim uniform (object_forces.wgsl).
    pub fn code(self) -> f32 {
        match self {
            ForceKind::Point => 0.0,
            ForceKind::Vortex => 1.0,
            ForceKind::Line => 2.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ForceKind::Point => "Point",
            ForceKind::Vortex => "Vortex",
            ForceKind::Line => "Line",
        }
    }
}

/// A localized force volume (issue #9), applied post-projection in
/// `object_forces.wgsl` (a pre-projection point field is mostly
/// cancelled by the pressure solve — measured during development).
/// Sign conventions: Point — strength > 0 repels from the centre,
/// < 0 attracts; point forces fight the projection every substep, so
/// bending a plume typically takes |strength| ≈ 60–120 (clamp ±150).
/// Vortex — positive strength rotates in the `cross(perp, axis)`
/// sense about `axis` (the emitter-swirl sense); ~1–4 is typical.
/// Line — positive strength pushes ALONG `axis` through a finite
/// segment (duct/wind-tunnel volume); negative pushes against it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ForceObject {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(rename = "type", default)]
    pub kind: ForceKind,
    /// World-space centre the field is measured from.
    pub position: [f32; 3],
    /// Influence radius in world units (point/line falloff scale;
    /// vortex radius where tangential acceleration peaks).
    pub radius: f32,
    /// Signed acceleration in world units/s².
    pub strength: f32,
    /// Vortex/Line axis (raw vector, normalized at pack time; ignored
    /// by point forces). Degenerate vectors fall back to +Y.
    #[serde(default = "default_y_axis")]
    pub axis: [f32; 3],
    /// Vortex: half-length of the column along `axis` (0 = infinite
    /// column). Line: segment half-length (0 = degenerate point jet).
    #[serde(default)]
    pub axial_half_len: f32,
}

impl Default for ForceObject {
    fn default() -> Self {
        Self {
            enabled: true,
            kind: ForceKind::Point,
            position: [DOMAIN_SIZE * 0.5, 4.5, DOMAIN_SIZE * 0.5],
            radius: 1.5,
            strength: 6.0,
            axis: default_y_axis(),
            axial_half_len: 0.0,
        }
    }
}

impl ForceObject {
    pub fn new(kind: ForceKind, position: [f32; 3], radius: f32, strength: f32) -> Self {
        Self {
            kind,
            position,
            radius,
            strength,
            ..Self::default()
        }
    }
}

/// Emitter volume shape (issue #7). Serialized as a lowercase string
/// so preset JSON stays hand-readable; `Disc` is the legacy squashed
/// ellipsoid and the serde default for old preset files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmitterShape {
    #[default]
    Disc,
    Sphere,
    Box,
    Cylinder,
    Capsule,
}

impl EmitterShape {
    /// All shapes, in UI order.
    pub const ALL: [EmitterShape; 5] = [
        EmitterShape::Disc,
        EmitterShape::Sphere,
        EmitterShape::Box,
        EmitterShape::Cylinder,
        EmitterShape::Capsule,
    ];

    /// Numeric code packed into the sim uniform (sources.wgsl).
    pub fn code(self) -> f32 {
        match self {
            EmitterShape::Disc => 0.0,
            EmitterShape::Sphere => 1.0,
            EmitterShape::Box => 2.0,
            EmitterShape::Cylinder => 3.0,
            EmitterShape::Capsule => 4.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            EmitterShape::Disc => "Disc",
            EmitterShape::Sphere => "Sphere",
            EmitterShape::Box => "Box",
            EmitterShape::Cylinder => "Cylinder",
            EmitterShape::Capsule => "Capsule",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Emitter {
    pub enabled: bool,
    /// World-space centre (x/z across the domain, y = base height).
    pub position: [f32; 3],
    /// Disc radius in world units (horizontal radius for all shapes).
    pub radius: f32,
    /// Emitter volume shape; legacy presets without it load as Disc.
    #[serde(default)]
    pub shape: EmitterShape,
    /// Total vertical size in world units (box/cylinder/capsule;
    /// disc and sphere ignore it).
    #[serde(default = "default_emitter_height")]
    pub height: f32,
    /// Overall injection rate multiplier.
    pub rate: f32,
    /// Fuel injected per second (burns into flame).
    pub fuel: f32,
    /// Smoke density injected per second.
    pub smoke: f32,
    /// Temperature injected (0 = cold, ~1 = hot core).
    pub temp: f32,
    /// Tangential swirl velocity added at the emitter.
    pub swirl: f32,
    /// Per-emitter smoke tint (issue #25 phase 1, colored smoke): a
    /// normalised multiplier on the global smoke colour, advected with
    /// the smoke field in a dedicated tint texture. White `[1,1,1]`
    /// (the default) is the legacy uncoloured look; red smoke is e.g.
    /// `[1.2, 0.25, 0.2]`. Only used when `Params::colored_smoke` is on.
    /// Omitted from preset JSON while white so shipped files are
    /// unchanged.
    #[serde(default = "default_white_tint", skip_serializing_if = "is_white_tint")]
    pub smoke_color: [f32; 3],
    /// Optional animated centre path (issue #8). Empty = use
    /// `position` exactly as before. Keys are sorted by frame in
    /// `Params::clamp()`; the emitter follows a Catmull-Rom curve and
    /// injects its path velocity scaled by `path_inherit_velocity`.
    #[serde(default)]
    pub path: Vec<PathKey>,
    /// How much of the path velocity (world units/s) is injected into
    /// the flow inside the emitter volume (0 = ignore motion, 1 = full).
    #[serde(default = "default_path_inherit")]
    pub path_inherit_velocity: f32,
}

fn default_path_inherit() -> f32 {
    1.0
}

/// Default per-emitter smoke tint (issue #25): white = legacy look.
fn default_white_tint() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

fn is_white_tint(c: &[f32; 3]) -> bool {
    c[0] == 1.0 && c[1] == 1.0 && c[2] == 1.0
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn default_emitter_height() -> f32 {
    0.9
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            enabled: true,
            position: [DOMAIN_SIZE * 0.5, 0.15, DOMAIN_SIZE * 0.5],
            radius: 0.85,
            shape: EmitterShape::Disc,
            height: default_emitter_height(),
            rate: 1.0,
            fuel: 2.4,
            smoke: 1.1,
            temp: 1.0,
            swirl: 0.6,
            smoke_color: default_white_tint(),
            path: Vec::new(),
            path_inherit_velocity: default_path_inherit(),
        }
    }
}

impl Emitter {
    pub fn new(
        position: [f32; 3],
        radius: f32,
        rate: f32,
        fuel: f32,
        smoke: f32,
        temp: f32,
        swirl: f32,
    ) -> Self {
        Self {
            enabled: true,
            position,
            radius,
            shape: EmitterShape::Disc,
            height: default_emitter_height(),
            rate,
            fuel,
            smoke,
            temp,
            swirl,
            smoke_color: default_white_tint(),
            path: Vec::new(),
            path_inherit_velocity: default_path_inherit(),
        }
    }

    /// Position + velocity (world units/s) on the emitter's animation
    /// path at timeline `frame`. Returns `None` for a static emitter
    /// (empty path), so callers keep the legacy packing path exactly.
    /// Keys must be sorted (guaranteed by `Params::clamp()` and the
    /// path editor).
    pub fn sample_path(&self, frame: f32, fps: f32) -> Option<([f32; 3], [f32; 3])> {
        if self.path.is_empty() {
            return None;
        }
        let fps = if fps.is_finite() && fps > 0.0 {
            fps
        } else {
            60.0
        };
        if self.path.len() == 1 {
            return Some((self.path[0].position, [0.0; 3]));
        }
        let first = &self.path[0];
        let last = &self.path[self.path.len() - 1];
        if frame <= first.frame as f32 {
            return Some((first.position, [0.0; 3]));
        }
        if frame >= last.frame as f32 {
            return Some((last.position, [0.0; 3]));
        }
        // Find the segment [a, b] containing `frame`.
        let mut seg = 0usize;
        for i in 0..self.path.len() - 1 {
            if frame >= self.path[i].frame as f32 && frame < self.path[i + 1].frame as f32 {
                seg = i;
                break;
            }
        }
        let a = &self.path[seg];
        let b = &self.path[seg + 1];
        let span = (b.frame as f32 - a.frame as f32).max(1.0);
        let t = ((frame - a.frame as f32) / span).clamp(0.0, 1.0);
        let p1 = a.position;
        let p2 = b.position;
        let p0 = if seg == 0 {
            [
                2.0 * p1[0] - p2[0],
                2.0 * p1[1] - p2[1],
                2.0 * p1[2] - p2[2],
            ]
        } else {
            self.path[seg - 1].position
        };
        let p3 = if seg + 2 < self.path.len() {
            self.path[seg + 2].position
        } else {
            [
                2.0 * p2[0] - p1[0],
                2.0 * p2[1] - p1[1],
                2.0 * p2[2] - p1[2],
            ]
        };
        let (pos, deriv) = catmull_rom(p0, p1, p2, p3, t);
        // derivative is per normalised segment t; convert to world/s.
        let scale = fps / span;
        let vel = [deriv[0] * scale, deriv[1] * scale, deriv[2] * scale];
        Some((pos, vel))
    }
}

/// Catmull-Rom position and analytic derivative at `t` in 0..=1.
fn catmull_rom(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    p3: [f32; 3],
    t: f32,
) -> ([f32; 3], [f32; 3]) {
    let t2 = t * t;
    let t3 = t2 * t;
    let mut pos = [0.0f32; 3];
    let mut der = [0.0f32; 3];
    for i in 0..3 {
        let a = p0[i];
        let b = p1[i];
        let c = p2[i];
        let d = p3[i];
        pos[i] = 0.5
            * (2.0 * b
                + (-a + c) * t
                + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                + (-a + 3.0 * b - 3.0 * c + d) * t3);
        der[i] = 0.5
            * ((-a + c)
                + 2.0 * (2.0 * a - 5.0 * b + 4.0 * c - d) * t
                + 3.0 * (-a + 3.0 * b - 3.0 * c + d) * t2);
    }
    (pos, der)
}

/// One-shot explosion (issue #35 v2): a fixed total impulse + total
/// scalar doses delivered over short, separate envelopes — flash
/// core (fuel/smoke/temp), shock shell (thin radial Δv + dust ring),
/// seeded vortex ring (mushroom), delayed afterburn reignition.
/// All doses are TOTALS (not per-second rates), front-loaded, with
/// compact-support profiles; see `Params::explosion_state`.
/// The v1 model (reverted `d0abe78`) sustained a radial acceleration
/// with a delayed-peaking envelope and a ballooning filled ball,
/// which read as a slow fog dome; v2 replaces the model, keeping
/// the gated-pass plumbing.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Explosion {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Blast centre in world units (required, like `Emitter.position`).
    pub position: [f32; 3],
    /// Timeline frame of ignition (converted via `Params.fps`).
    #[serde(default)]
    pub ignition_frame: u32,
    /// Core radius at ignition in metres.
    #[serde(default = "explosion_default_radius")]
    pub radius: f32,
    /// Total peak-shell radial Δv in m/s (integrated over the
    /// impulse envelope, independent of fps/substeps).
    #[serde(default = "explosion_default_impulse")]
    pub impulse: f32,
    /// Initial shock-front speed in m/s (front decelerates
    /// exponentially with `shock_decay`).
    #[serde(default = "explosion_default_shock_speed")]
    pub shock_speed: f32,
    /// Front deceleration time constant in seconds.
    #[serde(default = "explosion_default_shock_decay")]
    pub shock_decay: f32,
    /// Duration over which the impulse is delivered (seconds);
    /// front-loaded exponential, most Δv in the first third.
    #[serde(default = "explosion_default_impulse_duration")]
    pub impulse_duration: f32,
    /// Vortex-ring strength in m/s peak Δv (the mushroom mechanism).
    #[serde(default = "explosion_default_ring")]
    pub ring_strength: f32,
    /// Total fuel dose deposited in the flash core.
    #[serde(default = "explosion_default_fuel")]
    pub fuel: f32,
    /// Total smoke dose deposited in the flash core.
    #[serde(default = "explosion_default_smoke")]
    pub smoke: f32,
    /// Total temperature dose deposited in the flash core.
    #[serde(default = "explosion_default_temp")]
    pub temp: f32,
    /// Flash-core deposition duration in seconds.
    #[serde(default = "explosion_default_core_duration")]
    pub core_duration: f32,
    /// Total smoke dose deposited in the vortex-ring torus (the
    /// dust halo the ring velocity then expands). Deposited over a
    /// short window while the ring forms.
    #[serde(default = "explosion_default_shell")]
    pub ring_smoke: f32,
    /// Extra fuel dose reignited at the risen core after the delay.
    #[serde(default = "explosion_default_afterburn")]
    pub afterburn: f32,
    /// Delay before afterburn reignition, in seconds.
    #[serde(default = "explosion_default_afterburn_delay")]
    pub afterburn_delay: f32,
}

fn explosion_default_radius() -> f32 {
    0.7
}
fn explosion_default_impulse() -> f32 {
    9.0
}
fn explosion_default_shock_speed() -> f32 {
    7.0
}
fn explosion_default_shock_decay() -> f32 {
    0.45
}
fn explosion_default_impulse_duration() -> f32 {
    0.10
}
fn explosion_default_ring() -> f32 {
    4.0
}
fn explosion_default_fuel() -> f32 {
    3.0
}
fn explosion_default_smoke() -> f32 {
    1.6
}
fn explosion_default_temp() -> f32 {
    1.5
}
fn explosion_default_core_duration() -> f32 {
    0.10
}
fn explosion_default_shell() -> f32 {
    0.5
}
fn explosion_default_afterburn() -> f32 {
    0.6
}
fn explosion_default_afterburn_delay() -> f32 {
    0.40
}

impl Default for Explosion {
    fn default() -> Self {
        Self {
            enabled: true,
            position: [DOMAIN_SIZE * 0.5, 1.0, DOMAIN_SIZE * 0.5],
            ignition_frame: 0,
            radius: explosion_default_radius(),
            impulse: explosion_default_impulse(),
            shock_speed: explosion_default_shock_speed(),
            shock_decay: explosion_default_shock_decay(),
            impulse_duration: explosion_default_impulse_duration(),
            ring_strength: explosion_default_ring(),
            fuel: explosion_default_fuel(),
            smoke: explosion_default_smoke(),
            temp: explosion_default_temp(),
            core_duration: explosion_default_core_duration(),
            ring_smoke: explosion_default_shell(),
            afterburn: explosion_default_afterburn(),
            afterburn_delay: explosion_default_afterburn_delay(),
        }
    }
}

/// Per-substep explosion state packed for the GPU (issue #35):
/// all `*_step`/Δv values already include this substep's `dt`
/// weight, so their time integrals equal the configured totals.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExplosionState {
    pub position: [f32; 3],
    pub front_radius: f32,
    pub core_position: [f32; 3],
    pub core_radius: f32,
    pub dv_shell: f32,
    pub dv_ring: f32,
    pub ring_radius: f32,
    pub fuel_step: f32,
    pub smoke_step: f32,
    pub temp_step: f32,
    pub ring_step: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Params {
    // ---- simulation (GPU stable-fluids grid) ----
    /// Grid resolution per axis: 48 / 64 / 96 / 128.
    pub grid_res: u32,
    /// Cubic domain edge length in world units (issue #32; floor at
    /// y=0). Object positions are absolute world coordinates — they
    /// are NOT rescaled when the domain changes. Default 8.0 keeps
    /// legacy presets bit-identical.
    #[serde(default = "default_domain_size")]
    pub domain_size: f32,
    /// Sim sub-steps per displayed frame.
    pub substeps: u32,
    /// 0..=4 multiplier on the frame timestep.
    pub time_scale: f32,
    /// Scene frame rate (frames/s): the deterministic stepping cadence
    /// for headless renders, GUI sequence export and Step-once (one
    /// frame = 1/fps × time_scale). Live GUI play stays wall-clock —
    /// `time_scale` is the live speed there. Default 60 reproduces
    /// the former hard-coded cadence exactly (issue #11).
    #[serde(default = "default_fps")]
    pub fps: f32,
    /// Repeat-loop length in frames (0 = off, the default). When a
    /// stepped frame count reaches the bound the sim hard-resets —
    /// a clean restart (issue #11); seamless crossfade is deferred.
    #[serde(default)]
    pub loop_frames: u32,
    /// Loop behaviour (issue #11). Default `Repeat` reproduces the
    /// previous hard-reset behaviour for old presets.
    #[serde(default)]
    pub loop_mode: LoopMode,
    /// Seamless mode only: number of frames before the loop end over
    /// which the current fields are crossfaded into the saved
    /// loop-start state (0 = snap at the seam). Clamped to the loop
    /// length; default 12.
    #[serde(default = "default_loop_blend_frames")]
    pub loop_blend_frames: u32,
    /// Buoyant acceleration of hot gas (world units/s² at temp = 1).
    pub buoyancy: f32,
    /// Vorticity confinement strength (keeps small eddies alive).
    pub vorticity: f32,
    /// Velocity drag (1/s exponential damping).
    pub drag: f32,
    /// Curl-noise turbulence strength.
    pub turbulence: f32,
    /// Turbulence spatial frequency (domain repeats).
    pub turbulence_scale: f32,
    /// Turbulence evolution speed.
    pub turbulence_speed: f32,
    /// Noise seed (curl-noise turbulence + render detail erosion).
    /// 0 = legacy default texture, bit-identical to pre-seed builds.
    #[serde(default)]
    pub seed: u32,
    /// Constant wind acceleration (world units/s²).
    pub wind: [f32; 3],
    /// Jacobi pressure-solver iterations per sub-step.
    pub pressure_iters: u32,
    /// Smoke density decay (1/s).
    pub smoke_dissipation: f32,
    /// Fuel decay (1/s).
    pub fuel_dissipation: f32,
    /// Temperature cooling towards ambient (1/s).
    pub temp_cooling: f32,
    /// Fuel burn rate coupling (fuel * temp) (1/s).
    pub burn_rate: f32,
    /// Heat released per unit fuel burned.
    pub heat_release: f32,
    /// Smoke produced per unit fuel burned.
    pub smoke_yield: f32,
    // ---- fire shading ----
    /// 0 inferno, 1 ember/red, 2 blue gas, 3 toxic green, 4 custom (below).
    pub fire_palette: u32,
    /// Custom flame ramp stops (coolest → hottest), used when
    /// `fire_palette == 4`.  Edited with colour pickers in the UI.
    #[serde(default = "default_custom_fire_colors")]
    pub custom_fire_colors: [[f32; 3]; 5],
    /// Overall flame emission brightness.
    pub flame_intensity: f32,
    /// Blackbody bias: shifts the ramp hotter/cooler.
    pub flame_bias: f32,
    /// Fuel density needed before flame appears (erosion threshold).
    pub flame_threshold: f32,
    // ---- smoke shading ----
    /// Smoke extinction scale.
    pub smoke_density: f32,
    /// Smoke albedo.
    pub smoke_color: [f32; 3],
    /// How much nearby flame lights the smoke.
    pub smoke_flame_light: f32,
    /// Ambient smoke light level.
    pub ambient_light: f32,
    /// Directional (sun) light on smoke.
    pub sun_light: f32,
    /// Direction TO the sun (raw vector, normalized at pack time in
    /// engine.rs; magnitude ignored). Default matches the former
    /// hard-coded shader literal exactly.
    #[serde(default = "default_sun_direction")]
    pub sun_direction: [f32; 3],
    /// Self-shadowing of smoke towards the sun light (0..1 light-march blend).
    #[serde(default = "default_smoke_shadow")]
    pub smoke_shadow: f32,
    /// Noise detail erosion amount (0 = solid, 1 = wispy).
    pub detail: f32,
    /// Noise erosion scale.
    pub detail_scale: f32,
    // ---- renderer ----
    /// Raymarch steps (adaptive quality may lower this).
    pub raymarch_steps: u32,
    /// Exposure / tonemap multiplier.
    pub exposure: f32,
    /// Fraction of the surface rendered volumetrically.
    pub resolution_scale: f32,
    /// Vertical camera field of view in degrees (full angle between the
    /// top and bottom frustum edges). The half-angle feeds both the
    /// perspective raymarcher and the orthographic view height. Default
    /// 50° reproduces the former fixed 25° half-angle framing exactly.
    #[serde(default = "default_camera_fov_deg")]
    pub camera_fov_deg: f32,
    /// Background gradient top colour (linear HDR).
    pub background: [f32; 3],
    /// Render with transparent background (alpha = volume coverage).
    /// Affects exports; the viewport preview shows the volume on black.
    #[serde(default)]
    pub transparent_background: bool,
    /// Colored smoke (issue #25 phase 1): advect a per-emitter tint
    /// field (`Emitter::smoke_color`) with the smoke and multiply it
    /// into the smoke albedo at render time, so two emitters can lay
    /// down visibly different coloured plumes in one simulation.
    /// Default off: no extra textures are allocated, no extra passes
    /// dispatch, and renders are byte-identical to earlier releases.
    /// Omitted from preset JSON while off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub colored_smoke: bool,
    pub show_floor: bool,
    pub show_bounds: bool,
    /// Viewport editor overlays for emitters/forces/colliders/point
    /// lights and the domain box (issue #31). Editor-only: never
    /// baked into snapshots/sequences/FLIPBOOK exports.
    #[serde(default = "default_true")]
    pub show_object_outlines: bool,
    /// Automatically trade raymarch steps for frame-rate.
    pub auto_quality: bool,
    // ---- emitters ----
    pub emitters: Vec<Emitter>,
    // ---- force objects (issue #9; empty = stock behaviour) ----
    #[serde(default)]
    pub forces: Vec<ForceObject>,
    // ---- colliders (issue #10; empty = stock behaviour) ----
    #[serde(default)]
    pub colliders: Vec<Collider>,
    // ---- point lights (issue #15 phase 2; empty = sun-only, as before) ----
    #[serde(default)]
    pub point_lights: Vec<PointLight>,
    // ---- explosions (issue #35; empty = no dispatch, stock path) ----
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub explosions: Vec<Explosion>,
    // ---- per-face domain boundaries (issue #10; all-Wall = legacy) ----
    /// Boundary mode per face, order [x-, x+, y-, y+, z-, z-].
    /// All-Wall (the default) is omitted from preset JSON and runs
    /// the stock pass set bit-identically.
    #[serde(
        default = "default_domain_faces",
        skip_serializing_if = "all_faces_wall"
    )]
    pub domain_faces: [DomainFace; 6],
    // ---- OpenVDB export options (issue #20 phase 1; defaults = legacy) ----
    /// Axis preset baked into the VDB transform: "blender_zup" (default,
    /// Y-up sim rotated to Blender Z-up) or "yup" (identity rotation for
    /// Y-up DCCs such as Houdini/Maya). Unknown values clamp to the default.
    #[serde(default = "default_vdb_axis")]
    pub vdb_axis: String,
    /// Also export velocity as three scalar grids (velocity_x/y/z in the
    /// file's axis convention). Default off (legacy grid set).
    #[serde(default)]
    pub vdb_velocity: bool,
    /// Length-unit scale applied to the VDB voxel size: 1.0 = metres
    /// (default), 0.01 = centimetres. The writer stays dense; this only
    /// rescales the transform, not the voxel data.
    #[serde(default = "default_vdb_unit_scale")]
    pub vdb_unit_scale: f32,
    /// Near-empty threshold (0..=1): scalar-grid values below this and
    /// velocity components with |v| below this are written as 0.
    /// Default 0 reproduces the legacy keep-all-positive behaviour.
    #[serde(default)]
    pub vdb_threshold: f32,
    // ---- render passes & channel packing (issue #16) ----
    /// Render pass selector: "beauty" (default, legacy tonemapped
    /// output), "depth" (transmittance-weighted mean distance,
    /// normalised by the domain intersection segment), "smoke_mask"
    /// / "flame_mask" (1 − exp(−channel optical depth)), "emissive"
    /// (flame-only radiance through the beauty exposure/ACES path),
    /// or "temperature" (absorption-weighted mean temperature / 2).
    /// Scalar passes bypass exposure/tonemap; unknown names clamp to
    /// "beauty".
    #[serde(default = "default_render_pass")]
    pub render_pass: String,
    /// RGBA channel packing (phase 2): per-channel source names —
    /// "off", "depth", "smoke_mask", "flame_mask", "temperature" or
    /// "alpha" (volume coverage). Missing entries are off (rgb = 0,
    /// alpha = 1). Empty = packing off. At most 4 entries.
    #[serde(default)]
    pub pass_pack: Vec<String>,
    // ---- keyframed parameters (issue #12; empty = static values) ----
    #[serde(default)]
    pub tracks: Vec<ParamTrack>,
}

/// Selectable render pass names (issue #16), beauty first.
pub const RENDER_PASSES: [&str; 6] = [
    "beauty",
    "depth",
    "smoke_mask",
    "flame_mask",
    "emissive",
    "temperature",
];

/// Packable scalar channel source names (issue #16 phase 2).
pub const PASS_CHANNELS: [&str; 6] = [
    "off",
    "depth",
    "smoke_mask",
    "flame_mask",
    "temperature",
    "alpha",
];

/// Numeric pass id for the render uniform (mirrors render.wgsl).
pub fn render_pass_id_for(name: &str) -> u32 {
    match name {
        "depth" => 1,
        "smoke_mask" => 2,
        "flame_mask" => 3,
        "emissive" => 4,
        "temperature" => 5,
        _ => 0,
    }
}

/// Numeric channel-source id for the render uniform (mirrors
/// render.wgsl `pickChannel`): 0 off, 1 depth, 2 smoke, 3 flame,
/// 4 temperature, 5 alpha. Unknown names are off.
pub fn pass_channel_id_for(name: &str) -> u32 {
    match name {
        "depth" => 1,
        "smoke_mask" => 2,
        "flame_mask" => 3,
        "temperature" => 4,
        "alpha" => 5,
        _ => 0,
    }
}

fn v3(x: f32, y: f32, z: f32) -> [f32; 3] {
    [x, y, z]
}

fn default_smoke_shadow() -> f32 {
    0.7
}

fn default_camera_fov_deg() -> f32 {
    50.0
}

fn default_fps() -> f32 {
    60.0
}

fn default_loop_blend_frames() -> u32 {
    12
}

fn default_domain_size() -> f32 {
    DOMAIN_SIZE
}

fn default_sun_direction() -> [f32; 3] {
    [-0.45, 0.75, -0.40]
}

fn default_vdb_axis() -> String {
    "blender_zup".to_string()
}

fn default_vdb_unit_scale() -> f32 {
    1.0
}

fn default_render_pass() -> String {
    "beauty".to_string()
}

fn default_custom_fire_colors() -> [[f32; 3]; 5] {
    [
        [0.10, 0.01, 0.0],
        [0.60, 0.08, 0.0],
        [1.0, 0.35, 0.03],
        [1.0, 0.65, 0.12],
        [1.0, 0.90, 0.55],
    ]
}

impl Default for Params {
    fn default() -> Self {
        Self {
            grid_res: 64,
            domain_size: DOMAIN_SIZE,
            substeps: 2,
            time_scale: 1.0,
            fps: default_fps(),
            loop_frames: 0,
            loop_mode: LoopMode::Repeat,
            loop_blend_frames: default_loop_blend_frames(),
            buoyancy: 5.5,
            vorticity: 1.5,
            drag: 0.30,
            turbulence: 1.25,
            turbulence_scale: 3.0,
            turbulence_speed: 0.7,
            seed: 0,
            wind: v3(0.0, 0.0, 0.0),
            // Warm-started Jacobi: the pressure field persists across
            // steps, so 6 iterations/step converge temporally — measured
            // field stats at 6 vs 12 are near-identical (M4 A/B) at
            // roughly half the pressure-pass cost.
            pressure_iters: 6,
            smoke_dissipation: 0.13,
            fuel_dissipation: 0.15,
            temp_cooling: 1.25,
            burn_rate: 1.05,
            heat_release: 1.25,
            smoke_yield: 0.65,
            fire_palette: 0,
            custom_fire_colors: default_custom_fire_colors(),
            flame_intensity: 2.3,
            flame_bias: 0.15,
            flame_threshold: 0.12,
            smoke_density: 0.95,
            smoke_color: v3(0.36, 0.38, 0.43),
            smoke_flame_light: 0.7,
            ambient_light: 0.35,
            sun_light: 1.1,
            sun_direction: default_sun_direction(),
            smoke_shadow: 0.7,
            detail: 0.55,
            detail_scale: 3.0,
            raymarch_steps: 128,
            exposure: 1.05,
            resolution_scale: 1.0,
            camera_fov_deg: default_camera_fov_deg(),
            background: v3(0.02, 0.03, 0.05),
            transparent_background: false,
            colored_smoke: false,
            show_floor: true,
            show_bounds: false,
            show_object_outlines: true,
            auto_quality: true,
            emitters: vec![Emitter::default()],
            forces: Vec::new(),
            colliders: Vec::new(),
            point_lights: Vec::new(),
            explosions: Vec::new(),
            domain_faces: default_domain_faces(),
            vdb_axis: default_vdb_axis(),
            vdb_velocity: false,
            vdb_unit_scale: default_vdb_unit_scale(),
            vdb_threshold: 0.0,
            render_pass: default_render_pass(),
            pass_pack: Vec::new(),
            tracks: Vec::new(),
        }
    }
}

impl Params {
    /// Clamp every field into a sane range (used after JSON load / UI edits).
    pub fn clamp(&mut self) {
        // Domain first (issue #32): object position clamps below are
        // relative to it. Degenerate values reset like fps.
        if !self.domain_size.is_finite() || self.domain_size <= 0.0 {
            self.domain_size = DOMAIN_SIZE;
        }
        self.domain_size = self.domain_size.clamp(DOMAIN_MIN, DOMAIN_MAX);
        self.grid_res = self.grid_res.clamp(32, 256);
        self.substeps = self.substeps.clamp(1, 8);
        self.time_scale = self.time_scale.clamp(0.0, 4.0);
        if !self.fps.is_finite() || self.fps <= 0.0 {
            self.fps = 60.0;
        }
        self.fps = self.fps.clamp(12.0, 240.0);
        self.loop_frames = self.loop_frames.min(3600);
        self.loop_blend_frames = self.loop_blend_frames.min(120);
        self.buoyancy = self.buoyancy.clamp(0.0, 16.0);
        self.vorticity = self.vorticity.clamp(0.0, 6.0);
        self.drag = self.drag.clamp(0.0, 1.0);
        self.turbulence = self.turbulence.clamp(0.0, 4.0);
        self.turbulence_scale = self.turbulence_scale.clamp(0.2, 12.0);
        self.turbulence_speed = self.turbulence_speed.clamp(0.0, 2.0);
        for w in &mut self.wind {
            *w = w.clamp(-6.0, 6.0);
        }
        self.pressure_iters = self.pressure_iters.clamp(0, 32);
        self.smoke_dissipation = self.smoke_dissipation.clamp(0.0, 1.5);
        self.fuel_dissipation = self.fuel_dissipation.clamp(0.0, 1.5);
        self.temp_cooling = self.temp_cooling.clamp(0.0, 6.0);
        self.burn_rate = self.burn_rate.clamp(0.0, 6.0);
        self.heat_release = self.heat_release.clamp(0.0, 8.0);
        self.smoke_yield = self.smoke_yield.clamp(0.0, 3.0);
        self.fire_palette = self.fire_palette.min(4);
        for c in &mut self.custom_fire_colors {
            for v in c.iter_mut() {
                *v = v.clamp(0.0, 1.5);
            }
        }
        self.flame_intensity = self.flame_intensity.clamp(0.0, 8.0);
        self.flame_bias = self.flame_bias.clamp(-0.6, 0.9);
        self.flame_threshold = self.flame_threshold.clamp(0.0, 0.9);
        self.smoke_density = self.smoke_density.clamp(0.0, 5.0);
        for c in &mut self.smoke_color {
            *c = c.clamp(0.0, 1.5);
        }
        self.smoke_flame_light = self.smoke_flame_light.clamp(0.0, 4.0);
        self.ambient_light = self.ambient_light.clamp(0.0, 2.0);
        self.sun_light = self.sun_light.clamp(0.0, 3.0);
        // Direction is scale-invariant: no component clamp (that would
        // distort it); only a degenerate/zero vector resets to default.
        let sun_len2: f32 = self.sun_direction.iter().map(|c| c * c).sum();
        if !sun_len2.is_finite() || sun_len2 < 1e-12 {
            self.sun_direction = default_sun_direction();
        }
        self.smoke_shadow = self.smoke_shadow.clamp(0.0, 1.0);
        self.detail = self.detail.clamp(0.0, 1.0);
        self.detail_scale = self.detail_scale.clamp(0.5, 6.0);
        self.raymarch_steps = self.raymarch_steps.clamp(16, 384);
        self.exposure = self.exposure.clamp(0.05, 4.0);
        self.resolution_scale = self.resolution_scale.clamp(0.25, 2.5);
        self.camera_fov_deg = self.camera_fov_deg.clamp(10.0, 120.0);
        for c in &mut self.background {
            *c = c.clamp(0.0, 1.0);
        }
        self.emitters.truncate(MAX_EMITTERS);
        for e in &mut self.emitters {
            for p in &mut e.position {
                *p = p.clamp(-1.0, self.domain_size + 1.0);
            }
            e.position[1] = e.position[1].clamp(0.0, self.domain_size);
            e.radius = e.radius.clamp(0.05, 3.5);
            e.height = e.height.clamp(0.1, 4.0);
            e.rate = e.rate.clamp(0.0, 5.0);
            e.fuel = e.fuel.clamp(0.0, 12.0);
            e.smoke = e.smoke.clamp(0.0, 12.0);
            e.temp = e.temp.clamp(0.0, 2.0);
            e.swirl = e.swirl.clamp(0.0, 8.0);
            for c in &mut e.smoke_color {
                *c = c.clamp(0.0, 2.0);
            }
            e.path_inherit_velocity = e.path_inherit_velocity.clamp(0.0, 4.0);
            e.path.retain(|k| k.position.iter().all(|p| p.is_finite()));
            for k in &mut e.path {
                for p in &mut k.position {
                    *p = p.clamp(-1.0, self.domain_size + 1.0);
                }
                k.position[1] = k.position[1].clamp(0.0, self.domain_size);
            }
            e.path.truncate(MAX_PATH_KEYS);
            e.path.sort_by_key(|k| k.frame);
            // Duplicate frames: keep the *last* key (the path editor
            // replaces in-place; hand-edited JSON may duplicate).
            let mut dedup: Vec<PathKey> = Vec::with_capacity(e.path.len());
            for k in e.path.drain(..) {
                if let Some(last) = dedup.last_mut()
                    && last.frame == k.frame
                {
                    *last = k;
                    continue;
                }
                dedup.push(k);
            }
            e.path = dedup;
        }
        self.tracks.truncate(MAX_TRACKS);
        for t in &mut self.tracks {
            t.field = t.field.trim().to_string();
            t.keys.retain(|k| k.value.is_finite());
            t.keys.truncate(MAX_TRACK_KEYS);
            t.keys.sort_by_key(|k| k.frame);
            let mut dedup: Vec<Keyframe> = Vec::with_capacity(t.keys.len());
            for k in t.keys.drain(..) {
                if let Some(last) = dedup.last_mut()
                    && last.frame == k.frame
                {
                    *last = k;
                    continue;
                }
                dedup.push(k);
            }
            t.keys = dedup;
        }
        self.tracks
            .retain(|t| !t.field.is_empty() && !t.keys.is_empty());
        self.forces.truncate(MAX_FORCES);
        for f in &mut self.forces {
            for p in &mut f.position {
                *p = p.clamp(-1.0, self.domain_size + 1.0);
            }
            f.radius = f.radius.clamp(0.05, 4.0);
            f.strength = f.strength.clamp(-150.0, 150.0);
            f.axial_half_len = f.axial_half_len.clamp(0.0, 8.0);
            // Direction is scale-invariant: no component clamp, only a
            // degenerate/non-finite axis resets (sun_direction pattern).
            let ax_len2: f32 = f.axis.iter().map(|c| c * c).sum();
            if !ax_len2.is_finite() || ax_len2 < 1e-12 {
                f.axis = default_y_axis();
            }
        }
        self.colliders.truncate(MAX_COLLIDERS);
        for c in &mut self.colliders {
            for p in &mut c.position {
                *p = p.clamp(-2.0, self.domain_size + 2.0);
            }
            c.radius = c.radius.clamp(0.05, 4.0);
            for s in &mut c.size {
                *s = s.clamp(0.1, 8.0);
            }
            c.friction = c.friction.clamp(0.0, 1.0);
            let n_len2: f32 = c.normal.iter().map(|v| v * v).sum();
            if !n_len2.is_finite() || n_len2 < 1e-12 {
                c.normal = default_y_axis();
            }
        }
        self.point_lights.truncate(MAX_POINT_LIGHTS);
        for l in &mut self.point_lights {
            // Lights may sit outside the domain (collider range, not
            // the emitter range) — studio lights are not inside the box.
            for p in &mut l.position {
                *p = p.clamp(-2.0, self.domain_size + 2.0);
            }
            for c in &mut l.color {
                *c = c.clamp(0.0, 1.5);
            }
            l.intensity = l.intensity.clamp(0.0, 8.0);
            l.range = l.range.clamp(0.25, 16.0);
        }
        // Explosions (issue #35): dose/impulse envelopes clamp to the
        // stable ranges documented on the fields.
        self.explosions.truncate(MAX_EXPLOSIONS);
        for e in &mut self.explosions {
            e.position[0] = e.position[0].clamp(-1.0, self.domain_size + 1.0);
            e.position[2] = e.position[2].clamp(-1.0, self.domain_size + 1.0);
            e.position[1] = e.position[1].clamp(0.0, self.domain_size);
            e.radius = e.radius.clamp(0.08, 3.0);
            e.impulse = e.impulse.clamp(0.0, 25.0);
            e.shock_speed = e.shock_speed.clamp(0.0, 20.0);
            e.shock_decay = e.shock_decay.clamp(0.05, 3.0);
            e.impulse_duration = e.impulse_duration.clamp(0.03, 0.8);
            e.ring_strength = e.ring_strength.clamp(0.0, 14.0);
            e.fuel = e.fuel.clamp(0.0, 10.0);
            e.smoke = e.smoke.clamp(0.0, 10.0);
            e.temp = e.temp.clamp(0.0, 2.0);
            e.core_duration = e.core_duration.clamp(0.02, 1.2);
            e.ring_smoke = e.ring_smoke.clamp(0.0, 6.0);
            e.afterburn = e.afterburn.clamp(0.0, 3.0);
            e.afterburn_delay = e.afterburn_delay.clamp(0.0, 2.5);
        }
        // VDB export options (issue #20): unknown axis strings fall back
        // to the legacy Blender preset; degenerate scales reset to 1.
        if self.vdb_axis != "yup" && self.vdb_axis != "blender_zup" {
            self.vdb_axis = default_vdb_axis();
        }
        if !self.vdb_unit_scale.is_finite() || self.vdb_unit_scale <= 0.0 {
            self.vdb_unit_scale = 1.0;
        }
        self.vdb_unit_scale = self.vdb_unit_scale.clamp(0.001, 100.0);
        if !self.vdb_threshold.is_finite() {
            self.vdb_threshold = 0.0;
        }
        self.vdb_threshold = self.vdb_threshold.clamp(0.0, 1.0);
        // Render pass / packing (issue #16): unknown pass falls back
        // to beauty; packing keeps only known channel names (max 4).
        if !RENDER_PASSES.contains(&self.render_pass.as_str()) {
            self.render_pass = default_render_pass();
        }
        self.pass_pack
            .retain(|c| PASS_CHANNELS.contains(&c.as_str()));
        self.pass_pack.truncate(4);
    }

    /// Whether any domain face departs from the legacy Wall (issue
    /// #10): gates the variant boundary pass set in the engine.
    pub fn bc_active(&self) -> bool {
        !all_faces_wall(&self.domain_faces)
    }

    /// Explosion state at `sim_time_mid` (issue #35 v2), or `None`
    /// when the blast is disabled, not yet ignited, finished, or has
    /// nothing to deliver this substep. Pure function of
    /// (params, time, dt): the same fn drives GPU packing and the
    /// dispatch gate, so live/export/cache-restore all integrate
    /// the same totals. Age comes from accumulated `sim_time`
    /// (restored by cache/VDB/reset), not from the frame counter.
    pub fn explosion_state(
        &self,
        idx: usize,
        sim_time_mid: f32,
        dt: f32,
    ) -> Option<ExplosionState> {
        let e = self.explosions.get(idx)?;
        if !e.enabled || !dt.is_finite() || dt <= 0.0 || !sim_time_mid.is_finite() {
            return None;
        }
        let finite = e.position.iter().all(|v| v.is_finite())
            && e.radius.is_finite()
            && e.impulse.is_finite()
            && e.shock_speed.is_finite()
            && e.shock_decay.is_finite()
            && e.impulse_duration.is_finite()
            && e.ring_strength.is_finite()
            && e.fuel.is_finite()
            && e.smoke.is_finite()
            && e.temp.is_finite()
            && e.core_duration.is_finite()
            && e.ring_smoke.is_finite()
            && e.afterburn.is_finite()
            && e.afterburn_delay.is_finite();
        if !finite {
            return None;
        }
        if e.impulse <= 0.0
            && e.ring_strength <= 0.0
            && e.fuel <= 0.0
            && e.smoke <= 0.0
            && e.temp <= 0.0
            && e.ring_smoke <= 0.0
            && e.afterburn <= 0.0
        {
            return None;
        }
        let fps = if self.fps.is_finite() && self.fps > 0.0 {
            self.fps
        } else {
            60.0
        };
        let mut age = sim_time_mid - e.ignition_frame as f32 / fps;
        if self.loop_frames > 0 && self.loop_mode == LoopMode::Seamless {
            let len = self.loop_frames as f32 / fps;
            if len > 0.0 {
                age = age.rem_euclid(len);
            }
        }
        if age < 0.0 {
            return None;
        }
        let radius = e.radius.max(0.01);
        let decay = e.shock_decay.max(0.01);
        // Decelerating front: saturating exponential radius.
        let front_radius = radius + e.shock_speed * decay * (1.0 - (-age / decay).exp());
        // Front-loaded envelope (immediacy pass): exponential decay
        // with a very short smooth rise, so delivery peaks within
        // the first substep or two — no startup buildup. Integral
        // normalised to ~1 (denominator tuned by the integral test)
        // so substeps deliver the configured totals.
        let envelope = |age: f32, tau: f32| -> f32 {
            if age < 6.0 * tau {
                let rt = (age / (0.2 * tau)).clamp(0.0, 1.0);
                let rise = rt * rt * (3.0 - 2.0 * rt);
                (-age / tau).exp() * rise
            } else {
                0.0
            }
        };
        let tau_imp = e.impulse_duration.max(0.01) / 4.0;
        let w_imp = envelope(age, tau_imp) * dt / (0.95 * tau_imp);
        // Flash core uses the same immediate envelope (it used to be
        // a sin^2 bump peaking mid-duration — a visible swell).
        let core_dur = e.core_duration.max(0.01);
        let u_core = age / core_dur;
        let tau_core = core_dur / 4.0;
        let w_core = envelope(age, tau_core) * dt / (0.95 * tau_core);
        let core_pos = [
            e.position[0],
            e.position[1] + 0.9 * age.min(2.0 * core_dur + e.afterburn_delay),
            e.position[2],
        ];
        let core_radius = (radius * (1.0 + 0.6 * u_core)).min(2.2 * radius);
        // Ring smoke: short exponential window (0.7 s) peaked at
        // ignition, so the torus dose lands while the ring forms.
        let w_shell = if age < 0.7 {
            (-age / 0.22).exp() * dt / (0.22 * (1.0 - (-3.0f32).exp()))
        } else {
            0.0
        };
        // Afterburn: delayed sin^2 reignition at the risen core.
        let u_ab = (age - e.afterburn_delay) / 0.8;
        let w_ab = if (0.0..1.0).contains(&u_ab) {
            let s = (std::f32::consts::PI * u_ab).sin();
            s * s * dt / 0.4
        } else {
            0.0
        };
        let st = ExplosionState {
            position: e.position,
            front_radius,
            core_position: core_pos,
            core_radius,
            dv_shell: e.impulse * w_imp,
            // Peak swirl velocity dose this substep (engine converts
            // to circulation Gamma = 2*pi*sigma*dv_ring for the
            // Biot-Savart ring field in explosion.wgsl).
            dv_ring: e.ring_strength * w_imp,
            // Ring radius grows on its own slow timescale (the ring
            // expands as the bubble rolls over it), decoupled from
            // the fast shock front: 0.8r -> 1.28r over ~1.4 s.
            ring_radius: 0.8 * radius * (1.0 + 0.6 * (1.0 - (-age / 0.45).exp())),
            fuel_step: e.fuel * w_core + e.afterburn * w_ab,
            smoke_step: e.smoke * w_core,
            temp_step: e.temp * w_core + 0.55 * e.afterburn * w_ab,
            ring_step: e.ring_smoke * w_shell,
        };
        if st.dv_shell == 0.0
            && st.dv_ring == 0.0
            && st.fuel_step == 0.0
            && st.smoke_step == 0.0
            && st.temp_step == 0.0
            && st.ring_step == 0.0
        {
            return None;
        }
        Some(st)
    }

    /// Emitter properties addressable as `emitter<N>.<prop>`.
    pub const ANIMATABLE_EMITTER_FIELDS: &'static [&'static str] = &[
        "enabled",
        "position.x",
        "position.y",
        "position.z",
        "radius",
        "height",
        "rate",
        "fuel",
        "smoke",
        "temp",
        "swirl",
        "smoke_color.r",
        "smoke_color.g",
        "smoke_color.b",
        "path_inherit_velocity",
    ];

    /// Force-object properties addressable as `force<N>.<prop>`.
    pub const ANIMATABLE_FORCE_FIELDS: &'static [&'static str] = &[
        "enabled",
        "position.x",
        "position.y",
        "position.z",
        "radius",
        "strength",
        "axis.x",
        "axis.y",
        "axis.z",
        "axial_half_len",
    ];

    /// Collider properties addressable as `collider<N>.<prop>`.
    pub const ANIMATABLE_COLLIDER_FIELDS: &'static [&'static str] = &[
        "enabled",
        "position.x",
        "position.y",
        "position.z",
        "radius",
        "size.x",
        "size.y",
        "size.z",
        "normal.x",
        "normal.y",
        "normal.z",
        "friction",
        "subtract_smoke",
        "subtract_flame",
    ];

    /// Point-light properties addressable as `light<N>.<prop>`.
    pub const ANIMATABLE_LIGHT_FIELDS: &'static [&'static str] = &[
        "enabled",
        "position.x",
        "position.y",
        "position.z",
        "color.r",
        "color.g",
        "color.b",
        "intensity",
        "range",
    ];

    /// Explosion properties addressable as `explosion<N>.<prop>`
    /// (issue #35). `ignition_frame` is deliberately not animatable.
    pub const ANIMATABLE_EXPLOSION_FIELDS: &'static [&'static str] = &[
        "enabled",
        "position.x",
        "position.y",
        "position.z",
        "radius",
        "impulse",
        "shock_speed",
        "shock_decay",
        "impulse_duration",
        "ring_strength",
        "fuel",
        "smoke",
        "temp",
        "core_duration",
        "ring_smoke",
        "afterburn",
        "afterburn_delay",
    ];

    /// Field names offered for NEW keyframes (Animation panel picker
    /// and CLI `--keyframe`): the original target set of global
    /// scalars plus per-emitter rate/fuel/smoke/temp/swirl/radius/
    /// height. Broader fields (colours, vectors beyond wind, forces,
    /// colliders, lights, toggles) remain evaluatable for existing
    /// tracks via `set_field_value`, but are no longer offered.
    pub fn animatable_fields(&self) -> Vec<String> {
        const OFFERED_GLOBALS: [&str; 23] = [
            "buoyancy",
            "vorticity",
            "drag",
            "turbulence",
            "turbulence_scale",
            "turbulence_speed",
            "smoke_dissipation",
            "fuel_dissipation",
            "temp_cooling",
            "burn_rate",
            "heat_release",
            "smoke_yield",
            "flame_intensity",
            "flame_bias",
            "flame_threshold",
            "smoke_density",
            "smoke_flame_light",
            "ambient_light",
            "sun_light",
            "exposure",
            "wind.x",
            "wind.y",
            "wind.z",
        ];
        const OFFERED_EMITTER: [&str; 7] =
            ["rate", "fuel", "smoke", "temp", "swirl", "radius", "height"];
        let mut out: Vec<String> = OFFERED_GLOBALS.iter().map(|s| s.to_string()).collect();
        for i in 0..self.emitters.len() {
            for prop in OFFERED_EMITTER {
                out.push(format!("emitter{i}.{prop}"));
            }
        }
        // Explosions (issue #35): the energy subset is offered like
        // the emitter set; the rest stays evaluatable-only.
        const OFFERED_EXPLOSION: [&str; 7] = [
            "radius",
            "impulse",
            "shock_speed",
            "ring_strength",
            "fuel",
            "smoke",
            "temp",
        ];
        for i in 0..self.explosions.len() {
            for prop in OFFERED_EXPLOSION {
                out.push(format!("explosion{i}.{prop}"));
            }
        }
        out
    }

    /// Split `<prefix><N>.<prop>` and reject unknown properties.
    fn parse_indexed_field<'a>(
        field: &'a str,
        prefix: &str,
        props: &[&str],
    ) -> Option<(usize, &'a str)> {
        let rest = field.strip_prefix(prefix)?;
        let (idx, prop) = rest.split_once('.')?;
        let idx = idx.parse::<usize>().ok()?;
        props.contains(&prop).then_some((idx, prop))
    }

    /// Vector/colour component suffix (`.x/.r`, `.y/.g`, `.z/.b`).
    fn component_index(field: &str, base: &str) -> Option<usize> {
        let rest = field.strip_prefix(base)?.strip_prefix('.')?;
        match rest {
            "x" | "r" => Some(0),
            "y" | "g" => Some(1),
            "z" | "b" => Some(2),
            _ => None,
        }
    }

    /// `custom_fire_colors.<0..4>.<r|g|b>`.
    fn fire_color_component(field: &str) -> Option<(usize, usize)> {
        let rest = field.strip_prefix("custom_fire_colors.")?;
        let (idx, comp) = rest.split_once('.')?;
        let idx = idx.parse::<usize>().ok()?;
        if idx >= 5 {
            return None;
        }
        let comp = match comp {
            "r" => 0,
            "g" => 1,
            "b" => 2,
            _ => return None,
        };
        Some((idx, comp))
    }

    /// True when `field` may receive NEW keyframes: it must be in the
    /// offered set (`animatable_fields`). Existing tracks for broader
    /// fields still evaluate via `set_field_value`; they just cannot
    /// be newly authored through the panel or CLI.
    pub fn is_animatable_field(&self, field: &str) -> bool {
        self.animatable_fields().iter().any(|f| f == field)
    }

    /// Current (base, un-keyframed) value of an animatable field.
    pub fn field_value(&self, field: &str) -> Option<f32> {
        if let Some(i) = Self::component_index(field, "wind") {
            return Some(self.wind[i]);
        }
        if let Some(i) = Self::component_index(field, "sun_direction") {
            return Some(self.sun_direction[i]);
        }
        if let Some(i) = Self::component_index(field, "background") {
            return Some(self.background[i]);
        }
        if let Some(i) = Self::component_index(field, "smoke_color") {
            return Some(self.smoke_color[i]);
        }
        if let Some((i, c)) = Self::fire_color_component(field) {
            return Some(self.custom_fire_colors[i][c]);
        }
        let v = match field {
            "substeps" => self.substeps as f32,
            "buoyancy" => self.buoyancy,
            "vorticity" => self.vorticity,
            "drag" => self.drag,
            "turbulence" => self.turbulence,
            "turbulence_scale" => self.turbulence_scale,
            "turbulence_speed" => self.turbulence_speed,
            "pressure_iters" => self.pressure_iters as f32,
            "smoke_dissipation" => self.smoke_dissipation,
            "fuel_dissipation" => self.fuel_dissipation,
            "temp_cooling" => self.temp_cooling,
            "burn_rate" => self.burn_rate,
            "heat_release" => self.heat_release,
            "smoke_yield" => self.smoke_yield,
            "fire_palette" => self.fire_palette as f32,
            "flame_intensity" => self.flame_intensity,
            "flame_bias" => self.flame_bias,
            "flame_threshold" => self.flame_threshold,
            "smoke_density" => self.smoke_density,
            "smoke_flame_light" => self.smoke_flame_light,
            "ambient_light" => self.ambient_light,
            "sun_light" => self.sun_light,
            "smoke_shadow" => self.smoke_shadow,
            "detail" => self.detail,
            "detail_scale" => self.detail_scale,
            "exposure" => self.exposure,
            "camera_fov_deg" => self.camera_fov_deg,
            "transparent_background" => self.transparent_background as u8 as f32,
            "colored_smoke" => self.colored_smoke as u8 as f32,
            "show_floor" => self.show_floor as u8 as f32,
            "show_bounds" => self.show_bounds as u8 as f32,
            other => {
                if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "emitter", Self::ANIMATABLE_EMITTER_FIELDS)
                {
                    let e = self.emitters.get(idx)?;
                    match prop {
                        "enabled" => e.enabled as u8 as f32,
                        "position.x" => e.position[0],
                        "position.y" => e.position[1],
                        "position.z" => e.position[2],
                        "radius" => e.radius,
                        "height" => e.height,
                        "rate" => e.rate,
                        "fuel" => e.fuel,
                        "smoke" => e.smoke,
                        "temp" => e.temp,
                        "swirl" => e.swirl,
                        "smoke_color.r" => e.smoke_color[0],
                        "smoke_color.g" => e.smoke_color[1],
                        "smoke_color.b" => e.smoke_color[2],
                        "path_inherit_velocity" => e.path_inherit_velocity,
                        _ => return None,
                    }
                } else if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "force", Self::ANIMATABLE_FORCE_FIELDS)
                {
                    let f = self.forces.get(idx)?;
                    match prop {
                        "enabled" => f.enabled as u8 as f32,
                        "position.x" => f.position[0],
                        "position.y" => f.position[1],
                        "position.z" => f.position[2],
                        "radius" => f.radius,
                        "strength" => f.strength,
                        "axis.x" => f.axis[0],
                        "axis.y" => f.axis[1],
                        "axis.z" => f.axis[2],
                        "axial_half_len" => f.axial_half_len,
                        _ => return None,
                    }
                } else if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "collider", Self::ANIMATABLE_COLLIDER_FIELDS)
                {
                    let c = self.colliders.get(idx)?;
                    match prop {
                        "enabled" => c.enabled as u8 as f32,
                        "position.x" => c.position[0],
                        "position.y" => c.position[1],
                        "position.z" => c.position[2],
                        "radius" => c.radius,
                        "size.x" => c.size[0],
                        "size.y" => c.size[1],
                        "size.z" => c.size[2],
                        "normal.x" => c.normal[0],
                        "normal.y" => c.normal[1],
                        "normal.z" => c.normal[2],
                        "friction" => c.friction,
                        "subtract_smoke" => c.subtract_smoke as u8 as f32,
                        "subtract_flame" => c.subtract_flame as u8 as f32,
                        _ => return None,
                    }
                } else if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "light", Self::ANIMATABLE_LIGHT_FIELDS)
                {
                    let l = self.point_lights.get(idx)?;
                    match prop {
                        "enabled" => l.enabled as u8 as f32,
                        "position.x" => l.position[0],
                        "position.y" => l.position[1],
                        "position.z" => l.position[2],
                        "color.r" => l.color[0],
                        "color.g" => l.color[1],
                        "color.b" => l.color[2],
                        "intensity" => l.intensity,
                        "range" => l.range,
                        _ => return None,
                    }
                } else if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "explosion", Self::ANIMATABLE_EXPLOSION_FIELDS)
                {
                    let e = self.explosions.get(idx)?;
                    match prop {
                        "enabled" => e.enabled as u8 as f32,
                        "position.x" => e.position[0],
                        "position.y" => e.position[1],
                        "position.z" => e.position[2],
                        "radius" => e.radius,
                        "impulse" => e.impulse,
                        "shock_speed" => e.shock_speed,
                        "shock_decay" => e.shock_decay,
                        "impulse_duration" => e.impulse_duration,
                        "ring_strength" => e.ring_strength,
                        "fuel" => e.fuel,
                        "smoke" => e.smoke,
                        "temp" => e.temp,
                        "core_duration" => e.core_duration,
                        "ring_smoke" => e.ring_smoke,
                        "afterburn" => e.afterburn,
                        "afterburn_delay" => e.afterburn_delay,
                        _ => return None,
                    }
                } else {
                    return None;
                }
            }
        };
        Some(v)
    }

    /// Write an animatable field (used by track evaluation). Returns
    /// false for unknown fields or out-of-range indices.
    fn set_field_value(&mut self, field: &str, value: f32) -> bool {
        let b = value >= 0.5;
        if let Some(i) = Self::component_index(field, "wind") {
            self.wind[i] = value;
            return true;
        }
        if let Some(i) = Self::component_index(field, "sun_direction") {
            self.sun_direction[i] = value;
            return true;
        }
        if let Some(i) = Self::component_index(field, "background") {
            self.background[i] = value;
            return true;
        }
        if let Some(i) = Self::component_index(field, "smoke_color") {
            self.smoke_color[i] = value;
            return true;
        }
        if let Some((i, c)) = Self::fire_color_component(field) {
            self.custom_fire_colors[i][c] = value;
            return true;
        }
        match field {
            "substeps" => self.substeps = value.round().clamp(1.0, 8.0) as u32,
            "buoyancy" => self.buoyancy = value,
            "vorticity" => self.vorticity = value,
            "drag" => self.drag = value,
            "turbulence" => self.turbulence = value,
            "turbulence_scale" => self.turbulence_scale = value,
            "turbulence_speed" => self.turbulence_speed = value,
            "pressure_iters" => self.pressure_iters = value.round().clamp(0.0, 32.0) as u32,
            "smoke_dissipation" => self.smoke_dissipation = value,
            "fuel_dissipation" => self.fuel_dissipation = value,
            "temp_cooling" => self.temp_cooling = value,
            "burn_rate" => self.burn_rate = value,
            "heat_release" => self.heat_release = value,
            "smoke_yield" => self.smoke_yield = value,
            "fire_palette" => self.fire_palette = value.round().clamp(0.0, 4.0) as u32,
            "flame_intensity" => self.flame_intensity = value,
            "flame_bias" => self.flame_bias = value,
            "flame_threshold" => self.flame_threshold = value,
            "smoke_density" => self.smoke_density = value,
            "smoke_flame_light" => self.smoke_flame_light = value,
            "ambient_light" => self.ambient_light = value,
            "sun_light" => self.sun_light = value,
            "smoke_shadow" => self.smoke_shadow = value,
            "detail" => self.detail = value,
            "detail_scale" => self.detail_scale = value,
            "exposure" => self.exposure = value,
            "camera_fov_deg" => self.camera_fov_deg = value,
            "transparent_background" => self.transparent_background = b,
            "colored_smoke" => self.colored_smoke = b,
            "show_floor" => self.show_floor = b,
            "show_bounds" => self.show_bounds = b,
            other => {
                if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "emitter", Self::ANIMATABLE_EMITTER_FIELDS)
                {
                    let Some(e) = self.emitters.get_mut(idx) else {
                        return false;
                    };
                    match prop {
                        "enabled" => e.enabled = b,
                        "position.x" => e.position[0] = value,
                        "position.y" => e.position[1] = value,
                        "position.z" => e.position[2] = value,
                        "radius" => e.radius = value,
                        "height" => e.height = value,
                        "rate" => e.rate = value,
                        "fuel" => e.fuel = value,
                        "smoke" => e.smoke = value,
                        "temp" => e.temp = value,
                        "swirl" => e.swirl = value,
                        "smoke_color.r" => e.smoke_color[0] = value,
                        "smoke_color.g" => e.smoke_color[1] = value,
                        "smoke_color.b" => e.smoke_color[2] = value,
                        "path_inherit_velocity" => e.path_inherit_velocity = value,
                        _ => return false,
                    }
                } else if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "force", Self::ANIMATABLE_FORCE_FIELDS)
                {
                    let Some(f) = self.forces.get_mut(idx) else {
                        return false;
                    };
                    match prop {
                        "enabled" => f.enabled = b,
                        "position.x" => f.position[0] = value,
                        "position.y" => f.position[1] = value,
                        "position.z" => f.position[2] = value,
                        "radius" => f.radius = value,
                        "strength" => f.strength = value,
                        "axis.x" => f.axis[0] = value,
                        "axis.y" => f.axis[1] = value,
                        "axis.z" => f.axis[2] = value,
                        "axial_half_len" => f.axial_half_len = value,
                        _ => return false,
                    }
                } else if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "collider", Self::ANIMATABLE_COLLIDER_FIELDS)
                {
                    let Some(c) = self.colliders.get_mut(idx) else {
                        return false;
                    };
                    match prop {
                        "enabled" => c.enabled = b,
                        "position.x" => c.position[0] = value,
                        "position.y" => c.position[1] = value,
                        "position.z" => c.position[2] = value,
                        "radius" => c.radius = value,
                        "size.x" => c.size[0] = value,
                        "size.y" => c.size[1] = value,
                        "size.z" => c.size[2] = value,
                        "normal.x" => c.normal[0] = value,
                        "normal.y" => c.normal[1] = value,
                        "normal.z" => c.normal[2] = value,
                        "friction" => c.friction = value,
                        "subtract_smoke" => c.subtract_smoke = b,
                        "subtract_flame" => c.subtract_flame = b,
                        _ => return false,
                    }
                } else if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "light", Self::ANIMATABLE_LIGHT_FIELDS)
                {
                    let Some(l) = self.point_lights.get_mut(idx) else {
                        return false;
                    };
                    match prop {
                        "enabled" => l.enabled = b,
                        "position.x" => l.position[0] = value,
                        "position.y" => l.position[1] = value,
                        "position.z" => l.position[2] = value,
                        "color.r" => l.color[0] = value,
                        "color.g" => l.color[1] = value,
                        "color.b" => l.color[2] = value,
                        "intensity" => l.intensity = value,
                        "range" => l.range = value,
                        _ => return false,
                    }
                } else if let Some((idx, prop)) =
                    Self::parse_indexed_field(other, "explosion", Self::ANIMATABLE_EXPLOSION_FIELDS)
                {
                    let Some(e) = self.explosions.get_mut(idx) else {
                        return false;
                    };
                    match prop {
                        "enabled" => e.enabled = b,
                        "position.x" => e.position[0] = value,
                        "position.y" => e.position[1] = value,
                        "position.z" => e.position[2] = value,
                        "radius" => e.radius = value,
                        "impulse" => e.impulse = value,
                        "shock_speed" => e.shock_speed = value,
                        "shock_decay" => e.shock_decay = value,
                        "impulse_duration" => e.impulse_duration = value,
                        "ring_strength" => e.ring_strength = value,
                        "fuel" => e.fuel = value,
                        "smoke" => e.smoke = value,
                        "temp" => e.temp = value,
                        "core_duration" => e.core_duration = value,
                        "ring_smoke" => e.ring_smoke = value,
                        "afterburn" => e.afterburn = value,
                        "afterburn_delay" => e.afterburn_delay = value,
                        _ => return false,
                    }
                } else {
                    return false;
                }
            }
        }
        true
    }

    /// Add/replace a keyframe at `frame` for `field` (issue #12).
    /// Returns false when the field is not animatable.
    pub fn add_key(&mut self, field: &str, frame: u32, value: f32) -> bool {
        if !self.is_animatable_field(field) || !value.is_finite() {
            return false;
        }
        let pos = self.tracks.iter().position(|t| t.field == field);
        if let Some(pos) = pos {
            let track = &mut self.tracks[pos];
            track.keys.retain(|k| k.frame != frame);
            track.keys.push(Keyframe {
                frame,
                value,
                interp: KeyInterp::Linear,
            });
            track.keys.sort_by_key(|k| k.frame);
        } else {
            if self.tracks.len() >= MAX_TRACKS {
                return false;
            }
            self.tracks.push(ParamTrack {
                field: field.to_string(),
                keys: vec![Keyframe {
                    frame,
                    value,
                    interp: KeyInterp::Linear,
                }],
            });
        }
        true
    }

    /// Evaluate a sorted key list at `frame` (endpoints hold).
    fn eval_track(keys: &[Keyframe], frame: f32) -> Option<f32> {
        let first = keys.first()?;
        let last = keys.last()?;
        if frame <= first.frame as f32 {
            return Some(first.value);
        }
        if frame >= last.frame as f32 {
            return Some(last.value);
        }
        for i in 0..keys.len() - 1 {
            let a = &keys[i];
            let b = &keys[i + 1];
            if frame >= a.frame as f32 && frame < b.frame as f32 {
                let span = (b.frame as f32 - a.frame as f32).max(1.0);
                let mut t = ((frame - a.frame as f32) / span).clamp(0.0, 1.0);
                if a.interp == KeyInterp::Smooth {
                    t = t * t * (3.0 - 2.0 * t);
                }
                return Some(match a.interp {
                    KeyInterp::Constant => a.value,
                    KeyInterp::Linear | KeyInterp::Smooth => a.value + (b.value - a.value) * t,
                });
            }
        }
        Some(last.value)
    }

    /// Apply all tracks to the base values in-place at `frame`.
    /// Values are clamped afterwards, so a keyed value cannot escape
    /// the same ranges as the GUI sliders.
    pub fn apply_tracks(&mut self, frame: f32) {
        if self.tracks.is_empty() || !frame.is_finite() {
            return;
        }
        let values: Vec<(String, f32)> = self
            .tracks
            .iter()
            .filter_map(|t| {
                let v = Self::eval_track(&t.keys, frame)?;
                v.is_finite().then(|| (t.field.clone(), v))
            })
            .collect();
        for (field, value) in values {
            self.set_field_value(&field, value);
        }
    }

    /// Clone with keyframe tracks evaluated at `frame` (issue #12).
    /// Empty tracks return a plain clone, so static scenes are
    /// bit-identical to previous releases.
    pub fn evaluated_at(&self, frame: f32) -> Params {
        if self.tracks.is_empty() {
            return self.clone();
        }
        let mut p = self.clone();
        p.apply_tracks(frame);
        p.clamp();
        p
    }

    /// Numeric id of the selected render pass for the render uniform
    /// (issue #16); sanitized like `domain()` for GUI edits.
    pub fn render_pass_id(&self) -> u32 {
        render_pass_id_for(&self.render_pass)
    }

    /// True when the VDB export transform is the identity-rotation
    /// Y-up preset (issue #20); anything else is the legacy Blender one.
    pub fn vdb_y_up(&self) -> bool {
        self.vdb_axis == "yup"
    }

    /// `vdb_unit_scale` with the `clamp()` sanitization applied (GUI
    /// edits bypass `clamp()`); degenerate values mean metres.
    pub fn vdb_unit_scale_sanitized(&self) -> f32 {
        if self.vdb_unit_scale.is_finite() && self.vdb_unit_scale > 0.0 {
            self.vdb_unit_scale.clamp(0.001, 100.0)
        } else {
            1.0
        }
    }

    /// Domain edge length with the `clamp()` sanitization applied
    /// (GUI edits bypass `clamp()`; this is the pack-site defence for
    /// the sim/render uniforms, VDB cell and camera framing).
    pub fn domain(&self) -> f32 {
        if self.domain_size.is_finite() && self.domain_size > 0.0 {
            self.domain_size.clamp(DOMAIN_MIN, DOMAIN_MAX)
        } else {
            DOMAIN_SIZE
        }
    }

    /// Fixed timestep for one deterministic (export/headless/Step)
    /// frame in seconds. Sanitizes a degenerate fps the same way
    /// `clamp()` does (GUI edits bypass `clamp()`); at the default
    /// fps=60 this is exactly the former `1/60 * time_scale`.
    pub fn frame_dt(&self) -> f32 {
        let fps = if self.fps.is_finite() && self.fps > 0.0 {
            self.fps
        } else {
            60.0
        };
        (1.0 / fps) * self.time_scale
    }

    #[allow(dead_code)]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        let mut p: Params = serde_json::from_str(text)?;
        p.clamp();
        Ok(p)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Search/filter tags (issue #26); always emitted (repo style).
    #[serde(default)]
    pub tags: Vec<String>,
    /// Library category (issue #26); "" = uncategorised.
    #[serde(default)]
    pub category: String,
    pub params: Params,
}

impl Preset {
    fn new(
        name: &str,
        description: &str,
        tags: &[&str],
        category: &str,
        mut params: Params,
    ) -> Self {
        params.clamp();
        Self {
            name: name.to_string(),
            description: description.to_string(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            category: category.to_string(),
            params,
        }
    }
}

/// Normalize loaded preset metadata: tags trimmed/lowercased/deduped
/// (order-preserving), category trimmed.
fn normalize_preset_meta(p: &mut Preset) {
    let mut seen: Vec<String> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    for t in p.tags.drain(..) {
        let t = t.trim().to_lowercase();
        if !t.is_empty() && !seen.contains(&t) {
            seen.push(t.clone());
            tags.push(t);
        }
    }
    p.tags = tags;
    p.category = p.category.trim().to_string();
}

/// Display label for a preset's category ("" → "Uncategorised").
/// File-name stem for a preset (issue #26): spaces become underscores
/// ("Twin Jets" → "Twin_Jets"), the convention `--dump-preset all`
/// and thumbnail generation share.
pub fn preset_file_stem(name: &str) -> String {
    name.replace(' ', "_")
}

/// Preset-pack index JSON (issue #26 phase 2): a plain manifest a
/// human or external tool can read to discover a preset pack folder
/// (preset JSON + `thumbs/<stem>.png` per entry). Written next to
/// the `thumbs/` dir by `--dump-thumbs`; the shipped index is
/// drift-guarded by unit test. Not loaded by the app itself —
/// thumbnails resolve by the same stem convention in search dirs.
pub fn preset_index_json(presets: &[Preset]) -> String {
    let entries: Vec<serde_json::Value> = presets
        .iter()
        .map(|p| {
            let stem = preset_file_stem(&p.name);
            serde_json::json!({
                "name": p.name,
                "category": p.category,
                "tags": p.tags,
                "file": format!("{stem}.json"),
                "thumb": format!("thumbs/{stem}.png"),
            })
        })
        .collect();
    let index = serde_json::json!({
        "format": "spectrum-preset-pack",
        "version": 1,
        "presets": entries,
    });
    serde_json::to_string_pretty(&index).unwrap_or_default()
}

pub fn category_label(p: &Preset) -> &str {
    if p.category.is_empty() {
        "Uncategorised"
    } else {
        &p.category
    }
}

/// Indices of presets matching a search query + optional category
/// filter (issue #26). Query: whitespace-split tokens, every token
/// must substring-match (case-insensitive) the name, description,
/// category label, or any tag. Empty query + no category → all.
/// Category compares case-insensitively against `category_label`.
pub fn filter_preset_indices(
    presets: &[Preset],
    query: &str,
    category: Option<&str>,
) -> Vec<usize> {
    let tokens: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let cat = category.map(str::to_lowercase);
    let mut out = Vec::new();
    for (i, p) in presets.iter().enumerate() {
        if let Some(c) = &cat
            && category_label(p).to_lowercase() != *c
        {
            continue;
        }
        if tokens.is_empty() {
            out.push(i);
            continue;
        }
        let hay_name = p.name.to_lowercase();
        let hay_desc = p.description.to_lowercase();
        let hay_cat = category_label(p).to_lowercase();
        let hay_tags: Vec<String> = p.tags.iter().map(|t| t.to_lowercase()).collect();
        let matches = tokens.iter().all(|tok| {
            hay_name.contains(tok.as_str())
                || hay_desc.contains(tok.as_str())
                || hay_cat.contains(tok.as_str())
                || hay_tags.iter().any(|t| t.contains(tok.as_str()))
        });
        if matches {
            out.push(i);
        }
    }
    out
}

/// Built-in preset library (order is shown in the UI).
// Presets are built by overriding fields on the default params — that
// reads better than spelling out every field for every preset.
#[allow(clippy::field_reassign_with_default)]
pub fn builtin_presets() -> Vec<Preset> {
    let c = DOMAIN_SIZE * 0.5;
    let mut out = Vec::new();

    // Campfire — the default: warm orange fire, gentle smoke, lively turbulence.
    out.push(Preset::new(
        "Campfire",
        "Balanced camp fire with lazy smoke.",
        &["fire", "smoke", "default", "gentle", "outdoor"],
        "Fire",
        {
            let mut p = Params::default();
            p.emitters = vec![
                Emitter::new([c, 0.15, c], 1.0, 1.0, 2.4, 1.05, 1.0, 0.6),
                Emitter::new([c - 0.9, 0.15, c + 0.4], 0.45, 0.5, 1.2, 0.5, 0.85, 0.9),
            ];
            p
        },
    ));

    // Bunsen Burner — tight blue cone, almost no smoke.
    out.push(Preset::new(
        "Bunsen Burner",
        "Clean blue gas flame, minimal smoke.",
        &["gas", "blue", "clean", "smoke-free", "laboratory"],
        "Gas",
        {
            let mut p = Params::default();
            p.fire_palette = 2;
            p.emitters = vec![Emitter::new(
                [c, 0.12, c],
                0.55,
                1.15,
                4.5,
                0.03,
                1.15,
                0.15,
            )];
            p.buoyancy = 4.0;
            p.burn_rate = 0.55;
            p.turbulence = 0.35;
            p.smoke_yield = 0.02;
            p.smoke_density = 0.5;
            p.detail = 0.35;
            p.flame_threshold = 0.05;
            p.temp_cooling = 1.2;
            p
        },
    ));

    // Torch — tall thin flame, wind-blown.
    out.push(Preset::new(
        "Torch",
        "Tall narrow flame leaning in the wind.",
        &["fire", "wind", "tall", "lean", "outdoor"],
        "Fire",
        {
            let mut p = Params::default();
            p.emitters = vec![Emitter::new([c, 0.15, c], 0.7, 1.1, 3.4, 0.9, 1.05, 0.35)];
            p.wind = [0.7, 0.0, 0.25];
            p.buoyancy = 5.2;
            p.turbulence = 0.7;
            p.smoke_dissipation = 0.25;
            p
        },
    ));

    // Bonfire — big, hot, smoky, energetic.
    out.push(Preset::new(
        "Bonfire",
        "Large roaring fire with a heavy smoke column.",
        &["fire", "large", "heavy-smoke", "roaring", "outdoor"],
        "Fire",
        {
            let mut p = Params::default();
            p.grid_res = 96;
            p.emitters = vec![
                Emitter::new([c, 0.15, c], 1.5, 1.5, 4.5, 2.2, 1.1, 0.8),
                Emitter::new([c + 1.3, 0.15, c - 0.5], 0.8, 0.9, 2.5, 1.2, 1.0, 1.0),
            ];
            p.buoyancy = 5.5;
            p.turbulence = 1.5;
            p.vorticity = 1.8;
            p.smoke_density = 1.3;
            p.smoke_yield = 0.8;
            p.flame_intensity = 3.0;
            p
        },
    ));

    // Chimney Smoke — cold grey column, no flame at all.
    out.push(Preset::new(
        "Chimney Smoke",
        "Cold smoke column — no combustion.",
        &["smoke-only", "cold", "grey", "flame-free", "column"],
        "Smoke",
        {
            let mut p = Params::default();
            p.emitters = vec![Emitter::new([c, 0.2, c], 0.75, 1.2, 0.0, 3.0, 0.9, 0.25)];
            p.buoyancy = 5.5;
            p.turbulence = 0.55;
            p.burn_rate = 0.0;
            p.smoke_yield = 0.0;
            p.smoke_color = [0.32, 0.34, 0.40];
            p.smoke_flame_light = 0.0;
            p.ambient_light = 0.45;
            p.smoke_dissipation = 0.08;
            p.temp_cooling = 0.5;
            p.detail = 0.7;
            p
        },
    ));

    // Volcano Vent — violent dark plume with glowing core.
    out.push(Preset::new(
        "Volcano Vent",
        "Violent eruption: dark ash and a hot core.",
        &["eruption", "ash", "dark", "turbulent", "hot-core"],
        "Smoke",
        {
            let mut p = Params::default();
            p.grid_res = 96;
            p.pressure_iters = 28;
            p.emitters = vec![Emitter::new([c, 0.15, c], 1.1, 1.8, 2.0, 3.2, 1.3, 1.6)];
            p.buoyancy = 6.2;
            p.turbulence = 2.2;
            p.turbulence_speed = 1.2;
            p.vorticity = 2.4;
            p.smoke_color = [0.16, 0.15, 0.16];
            p.smoke_density = 1.6;
            p.smoke_flame_light = 1.8;
            p.smoke_dissipation = 0.10;
            p.heat_release = 3.0;
            p
        },
    ));

    // Blue Gas Flare — industrial flare stack look.
    out.push(Preset::new(
        "Gas Flare",
        "Industrial blue flare, mostly invisible smoke.",
        &["gas", "blue", "industrial", "wind", "smoke-free"],
        "Gas",
        {
            let mut p = Params::default();
            p.fire_palette = 2;
            p.emitters = vec![Emitter::new([c, 0.3, c], 0.5, 1.3, 3.6, 0.15, 1.05, 0.2)];
            p.wind = [0.45, 0.0, -0.2];
            p.buoyancy = 4.0;
            p.smoke_yield = 0.05;
            p.smoke_density = 0.45;
            p.flame_intensity = 2.2;
            p
        },
    ));

    // Twin Jets — two angled sources colliding (shows off swirl/turbulence).
    out.push(Preset::new(
        "Twin Jets",
        "Two swirling jets collide and mix.",
        &["jets", "swirl", "turbulence", "demo", "colliding"],
        "Fire",
        {
            let mut p = Params::default();
            p.emitters = vec![
                Emitter::new([c - 1.2, 0.15, c], 0.55, 1.1, 2.6, 1.0, 1.0, 2.2),
                Emitter::new([c + 1.2, 0.15, c], 0.55, 1.1, 2.6, 1.0, 1.0, -2.2f32.abs()),
            ];
            p.emitters[1].swirl = 2.2;
            p.vorticity = 2.0;
            p.turbulence = 1.4;
            p
        },
    ));

    // Fireball — airburst explosion, no steady emitter (issue #35).
    // One-shot Δv + flash core + seeded vortex ring; a point-light
    // track flashes with the blast (lights shade smoke only).
    out.push(Preset::new(
        "Fireball",
        "Airburst fireball: flash, shockwave and rising mushroom cap.",
        &["explosion", "fireball", "shockwave", "airburst"],
        "Explosion",
        {
            let mut p = Params::default();
            p.grid_res = 96;
            p.pressure_iters = 12;
            p.substeps = 3;
            p.emitters = Vec::new();
            p.explosions = vec![Explosion {
                position: [c, 1.9, c],
                ignition_frame: 8,
                radius: 0.95,
                impulse: 15.0,
                shock_speed: 10.0,
                shock_decay: 0.5,
                impulse_duration: 0.08,
                ring_strength: 7.5,
                fuel: 4.2,
                smoke: 2.6,
                temp: 1.9,
                core_duration: 0.10,
                ring_smoke: 1.4,
                afterburn: 1.6,
                afterburn_delay: 0.3,
                ..Explosion::default()
            }];
            p.point_lights = vec![PointLight {
                position: [c, 1.9, c],
                color: [1.0, 0.8, 0.55],
                intensity: 0.0,
                range: 9.0,
                ..PointLight::default()
            }];
            p.tracks.push(ParamTrack {
                field: "light0.intensity".to_string(),
                keys: [(7, 0.0), (9, 7.0), (22, 1.5), (70, 0.0)]
                    .iter()
                    .map(|&(frame, value)| Keyframe {
                        frame,
                        value,
                        interp: KeyInterp::Linear,
                    })
                    .collect(),
            });
            p.buoyancy = 6.5;
            p.vorticity = 2.8;
            p.drag = 0.22;
            p.turbulence = 2.8;
            p.turbulence_scale = 2.6;
            p.turbulence_speed = 0.9;
            p.smoke_dissipation = 0.10;
            p.fuel_dissipation = 0.06;
            p.temp_cooling = 0.9;
            p.burn_rate = 1.25;
            p.heat_release = 1.6;
            p.smoke_yield = 0.75;
            p.flame_intensity = 2.8;
            p.loop_frames = 300;
            p
        },
    ));

    // Ground Blast — established plume blown out at the base, then
    // the emitter reignites underneath (real afterburn column).
    out.push(Preset::new(
        "Ground Blast",
        "Ground burst through a live plume, then reignition.",
        &["explosion", "ground", "plume", "afterburn"],
        "Explosion",
        {
            let mut p = Params::default();
            p.grid_res = 96;
            p.pressure_iters = 12;
            p.substeps = 3;
            p.emitters = vec![Emitter::new([c, 0.15, c], 1.0, 0.85, 2.4, 1.0, 1.05, 0.7)];
            p.add_key("emitter0.rate", 0, 0.85);
            p.add_key("emitter0.rate", 50, 0.85);
            p.add_key("emitter0.rate", 70, 0.25);
            p.add_key("emitter0.rate", 115, 0.85);
            p.explosions = vec![Explosion {
                position: [c, 1.0, c],
                ignition_frame: 55,
                radius: 0.9,
                impulse: 14.0,
                shock_speed: 10.0,
                shock_decay: 0.4,
                impulse_duration: 0.08,
                ring_strength: 6.5,
                fuel: 3.2,
                smoke: 2.2,
                temp: 1.8,
                core_duration: 0.10,
                ring_smoke: 1.4,
                afterburn: 1.0,
                afterburn_delay: 0.3,
                ..Explosion::default()
            }];
            p.buoyancy = 5.8;
            p.vorticity = 1.9;
            p.drag = 0.28;
            p.turbulence = 1.7;
            p.turbulence_scale = 3.0;
            p.turbulence_speed = 0.8;
            p.smoke_dissipation = 0.16;
            p.fuel_dissipation = 0.12;
            p.temp_cooling = 1.1;
            p.burn_rate = 1.15;
            p.heat_release = 1.4;
            p.smoke_yield = 0.7;
            p
        },
    ));

    // Shock Ring — weak fire, strong dust ring showcase.
    out.push(Preset::new(
        "Shock Ring",
        "Dust shock ring with a vortex-ring smoke halo.",
        &["explosion", "ring", "dust", "shockwave"],
        "Explosion",
        {
            let mut p = Params::default();
            p.grid_res = 96;
            p.pressure_iters = 12;
            p.substeps = 3;
            p.emitters = Vec::new();
            p.explosions = vec![Explosion {
                position: [c, 1.3, c],
                ignition_frame: 8,
                radius: 0.8,
                impulse: 17.0,
                shock_speed: 12.0,
                shock_decay: 0.3,
                impulse_duration: 0.07,
                ring_strength: 9.0,
                fuel: 0.5,
                smoke: 0.7,
                temp: 0.6,
                core_duration: 0.10,
                ring_smoke: 3.4,
                afterburn: 0.1,
                afterburn_delay: 0.5,
                ..Explosion::default()
            }];
            p.buoyancy = 4.2;
            p.vorticity = 2.6;
            p.drag = 0.35;
            p.turbulence = 1.0;
            p.turbulence_scale = 2.2;
            p.turbulence_speed = 0.6;
            p.smoke_dissipation = 0.10;
            p.fuel_dissipation = 0.3;
            p.temp_cooling = 1.8;
            p.burn_rate = 0.8;
            p.heat_release = 0.9;
            p.smoke_yield = 0.5;
            p.smoke_density = 1.3;
            p.detail = 0.45;
            p.loop_frames = 360;
            p
        },
    ));

    // Nuke — huge airburst with a delayed secondary blast (issue #35,
    // owner request): maximum-scale impulse/doses, fast buoyant rise,
    // persistent mushroom cap. Grid 128 for the violent transient.
    out.push(Preset::new(
        "Nuke",
        "Airburst mushroom cloud with a delayed secondary flash.",
        &["explosion", "nuke", "mushroom", "airburst", "maximum"],
        "Explosion",
        {
            let mut p = Params::default();
            p.grid_res = 128;
            p.pressure_iters = 16;
            p.substeps = 3;
            p.emitters = Vec::new();
            p.explosions = vec![
                Explosion {
                    position: [c, 1.7, c],
                    ignition_frame: 10,
                    radius: 1.3,
                    impulse: 17.0,
                    shock_speed: 12.0,
                    shock_decay: 0.6,
                    impulse_duration: 0.11,
                    ring_strength: 8.0,
                    fuel: 5.0,
                    smoke: 3.4,
                    temp: 2.0,
                    core_duration: 0.35,
                    ring_smoke: 2.2,
                    afterburn: 2.0,
                    afterburn_delay: 0.6,
                    ..Explosion::default()
                },
                Explosion {
                    position: [c + 0.9, 2.0, c - 0.6],
                    ignition_frame: 95,
                    radius: 0.8,
                    impulse: 10.0,
                    shock_speed: 9.0,
                    shock_decay: 0.5,
                    impulse_duration: 0.08,
                    ring_strength: 6.0,
                    fuel: 2.2,
                    smoke: 1.6,
                    temp: 1.7,
                    core_duration: 0.12,
                    ring_smoke: 1.0,
                    afterburn: 0.8,
                    afterburn_delay: 0.4,
                    ..Explosion::default()
                },
            ];
            p.point_lights = vec![PointLight {
                position: [c, 1.7, c],
                color: [1.0, 0.85, 0.6],
                intensity: 0.0,
                range: 16.0,
                ..PointLight::default()
            }];
            p.tracks.push(ParamTrack {
                field: "light0.intensity".to_string(),
                keys: [(9, 0.0), (11, 8.0), (30, 2.0), (120, 0.0)]
                    .iter()
                    .map(|&(frame, value)| Keyframe {
                        frame,
                        value,
                        interp: KeyInterp::Linear,
                    })
                    .collect(),
            });
            p.buoyancy = 4.8;
            p.vorticity = 2.8;
            p.drag = 0.26;
            p.turbulence = 2.6;
            p.turbulence_scale = 2.4;
            p.turbulence_speed = 1.0;
            p.smoke_dissipation = 0.13;
            // Open ceiling: the cap vents out of the volume instead
            // of pooling into a slab (issue #10 boundary set).
            p.domain_faces = [
                DomainFace::Wall,
                DomainFace::Wall,
                DomainFace::Wall,
                DomainFace::Open,
                DomainFace::Wall,
                DomainFace::Wall,
            ];
            p.fuel_dissipation = 0.08;
            p.temp_cooling = 0.9;
            p.burn_rate = 1.35;
            p.heat_release = 1.8;
            p.smoke_yield = 0.65;
            p.flame_intensity = 3.4;
            p.smoke_density = 1.0;
            p.detail = 0.7;
            p.loop_frames = 480;
            p
        },
    ));

    out
}

/// Load user presets from `presets/*.json` in the given directories.
/// Duplicate names (case-insensitive) keep the first occurrence — the
/// search dirs are deduped first, but two different files in different
/// dirs can still share a name.
pub fn load_user_presets(dirs: &[std::path::PathBuf]) -> Vec<Preset> {
    let mut out: Vec<Preset> = Vec::new();
    let push_unique = |p: Preset, out: &mut Vec<Preset>| {
        if !out.iter().any(|x| x.name.eq_ignore_ascii_case(&p.name)) {
            out.push(p);
        }
    };
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        paths.sort();
        for path in paths {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            // Accept either a full Preset object or a bare Params object.
            // Both paths clamp + normalize metadata (previously the
            // full-Preset path skipped clamp() — a hand-edited file
            // could smuggle out-of-range values into the GUI).
            if let Ok(mut p) = serde_json::from_str::<Preset>(&text) {
                p.params.clamp();
                normalize_preset_meta(&mut p);
                push_unique(p, &mut out);
            } else if let Ok(params) = Params::from_json(&text) {
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("preset")
                    .to_string();
                push_unique(
                    Preset {
                        name,
                        description: "User preset".into(),
                        tags: Vec::new(),
                        category: String::new(),
                        params,
                    },
                    &mut out,
                );
            }
        }
    }
    out
}

/// True when `exe` lives inside a macOS `.app` bundle
/// (`.../Spectrum.app/Contents/MacOS/spectrum`). Only called from the
/// macOS app-support path and from tests, so cfg-gate it to keep
/// `clippy -D warnings` clean on Windows/Linux prod builds.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn is_in_app_bundle(exe: &std::path::Path) -> bool {
    exe.components()
        .any(|c| c.as_os_str().to_string_lossy().ends_with(".app"))
}

/// Bundled-resources presets dir for a bundle exe:
/// `Contents/MacOS/spectrum` -> `Contents/Resources/presets`.
/// The release `.dmg` ships presets there, so the app must look there —
/// `<exe-dir>/presets` alone would miss them (issue #6).
fn bundle_resources_presets_dir(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents = macos_dir.parent()?;
    if contents.file_name()?.to_str()? != "Contents" {
        return None;
    }
    Some(contents.join("Resources").join("presets"))
}

/// Writable per-user data dir for a Finder-launched macOS bundle
/// (`~/Library/Application Support/Spectrum`). A bundled app has an
/// arbitrary CWD (often `/`) and its bundle may be read-only, so
/// CWD-relative writes would fail or land in unexpected places.
fn bundled_app_support_dir() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().ok()?;
        if !is_in_app_bundle(&exe) {
            return None;
        }
        let home = std::env::var_os("HOME")?;
        if home.is_empty() {
            return None;
        }
        Some(std::path::PathBuf::from(home).join("Library/Application Support/Spectrum"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Directory user presets are saved to: the per-user app-support dir when
/// running as a bundled macOS app, otherwise `./presets` (dev workflow).
pub fn user_presets_dir() -> std::path::PathBuf {
    bundled_app_support_dir()
        .map(|d| d.join("presets"))
        .unwrap_or_else(|| std::path::PathBuf::from("presets"))
}

/// Base directory for GUI exports (snapshots, VDB, sequences): same
/// bundle-aware rule as [`user_presets_dir`].
pub fn user_exports_dir() -> std::path::PathBuf {
    bundled_app_support_dir()
        .map(|d| d.join("exports"))
        .unwrap_or_else(|| std::path::PathBuf::from("exports"))
}

/// Directories searched for user presets: the writable user dir first
/// (so a user's own saved preset wins), then CWD, then bundle resources
/// (macOS `.app`), then the executable's directory. The same physical
/// directory found via several routes (common when running from the
/// repo root, where CWD == exe dir) is returned only once.
pub fn preset_search_dirs() -> Vec<std::path::PathBuf> {
    let mut candidates = vec![user_presets_dir(), std::path::PathBuf::from("presets")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(resources) = bundle_resources_presets_dir(&exe) {
            candidates.push(resources);
        }
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("presets"));
        }
    }
    let key = |p: &std::path::Path| -> String {
        let abs = std::fs::canonicalize(p)
            .unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
        let s = abs.to_string_lossy().to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for c in candidates {
        let k = key(&c);
        if !seen.contains(&k) {
            seen.push(k);
            dirs.push(c);
        }
    }
    dirs
}

/// Merge user presets into the built-in list: same-name (case-insensitive)
/// replaces in place, new names append. Pure — testable without the FS.
pub fn merge_presets(builtins: Vec<Preset>, users: Vec<Preset>) -> Vec<Preset> {
    let mut out = builtins;
    for user in users {
        if let Some(existing) = out
            .iter_mut()
            .find(|x| x.name.eq_ignore_ascii_case(&user.name))
        {
            *existing = user;
        } else {
            out.push(user);
        }
    }
    out
}

/// Built-in presets with user presets merged in: a user preset whose name
/// matches a built-in (case-insensitive) *replaces* it in place; new user
/// presets are appended.  This is the single preset list used everywhere.
pub fn all_presets() -> Vec<Preset> {
    merge_presets(builtin_presets(), load_user_presets(&preset_search_dirs()))
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)] // tests deliberately poke fields
mod tests {
    use super::*;

    #[test]
    fn builtin_presets_are_valid_and_distinct() {
        let presets = builtin_presets();
        assert!(presets.len() >= 6, "expected at least 6 built-in presets");
        let names: Vec<&str> = presets.iter().map(|p| p.name.as_str()).collect();
        for expected in [
            "Campfire",
            "Bunsen Burner",
            "Torch",
            "Bonfire",
            "Chimney Smoke",
            "Volcano Vent",
            "Gas Flare",
        ] {
            assert!(names.contains(&expected), "missing preset {expected}");
        }
        // Campfire must have fuel+smoke; Chimney must have no fuel.
        let camp = presets.iter().find(|p| p.name == "Campfire").unwrap();
        assert!(
            camp.params
                .emitters
                .iter()
                .any(|e| e.fuel > 0.0 && e.smoke > 0.0)
        );
        let chim = presets.iter().find(|p| p.name == "Chimney Smoke").unwrap();
        assert!(chim.params.emitters.iter().all(|e| e.fuel == 0.0));
        assert!(chim.params.emitters.iter().any(|e| e.smoke > 0.0));
        // Blue presets use palette 2.
        let bunsen = presets.iter().find(|p| p.name == "Bunsen Burner").unwrap();
        assert_eq!(bunsen.params.fire_palette, 2);
    }

    #[test]
    fn params_json_roundtrip() {
        let mut p = Params::default();
        p.buoyancy = 7.25;
        p.camera_fov_deg = 35.0;
        p.sun_direction = [0.0, 1.0, 0.0];
        p.seed = 42;
        p.fps = 24.0;
        p.loop_frames = 120;
        p.emitters[0].shape = EmitterShape::Box;
        p.emitters[0].height = 2.5;
        p.emitters
            .push(Emitter::new([1.0, 0.2, 2.0], 0.5, 1.5, 3.0, 1.0, 1.1, 0.4));
        let text = p.to_json();
        let back = Params::from_json(&text).expect("roundtrip");
        assert!((back.buoyancy - 7.25).abs() < 1e-6);
        assert!((back.camera_fov_deg - 35.0).abs() < 1e-6);
        assert_eq!(back.sun_direction, [0.0, 1.0, 0.0]);
        assert_eq!(back.seed, 42);
        assert!((back.fps - 24.0).abs() < 1e-6);
        assert_eq!(back.loop_frames, 120);
        assert_eq!(back.emitters[0].shape, EmitterShape::Box);
        assert!((back.emitters[0].height - 2.5).abs() < 1e-6);
        assert_eq!(back.emitters.len(), p.emitters.len());
        assert!((back.emitters[1].position[2] - 2.0).abs() < 1e-6);
    }

    #[test]
    fn preset_json_roundtrip() {
        let presets = builtin_presets();
        let text = serde_json::to_string(&presets[0]).unwrap();
        let back: Preset = serde_json::from_str(&text).unwrap();
        assert_eq!(back.name, presets[0].name);
        assert_eq!(back.tags, presets[0].tags);
        assert_eq!(back.category, presets[0].category);
    }

    #[test]
    fn clamp_limits_values() {
        let mut p = Params::default();
        p.buoyancy = 1000.0;
        p.grid_res = 9999;
        p.fire_palette = 99;
        p.camera_fov_deg = 999.0;
        p.emitters[0].radius = -5.0;
        p.emitters[0].height = 99.0;
        p.clamp();
        assert!(p.buoyancy <= 16.0);
        assert!(p.grid_res <= 256);
        assert!(p.fire_palette <= 4);
        assert!(p.camera_fov_deg <= 120.0);
        assert!(p.emitters[0].height <= 4.0);
        assert!(p.emitters[0].radius >= 0.05);
    }

    #[test]
    fn old_preset_json_without_camera_fov_loads() {
        // Preset files saved before `camera_fov_deg` existed must still
        // load with the default (50° = the former fixed framing).
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("camera_fov_deg");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert!((back.camera_fov_deg - 50.0).abs() < 1e-6);
    }

    #[test]
    fn colored_smoke_defaults_and_legacy_json() {
        // Issue #25: legacy JSON (no colored_smoke / emitter tint)
        // loads off + white, and default Params serialize without
        // the new keys (shipped preset files stay byte-identical).
        let text = Params::default().to_json();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(value.get("colored_smoke").is_none());
        let back = Params::from_json(&text).expect("legacy JSON");
        assert!(!back.colored_smoke);
        assert_eq!(back.emitters[0].smoke_color, [1.0, 1.0, 1.0]);
        // Enabled + tinted round-trips through JSON.
        let mut p = Params::default();
        p.colored_smoke = true;
        p.emitters[0].smoke_color = [1.2, 0.25, 0.2];
        let back = Params::from_json(&p.to_json()).expect("tinted JSON");
        assert!(back.colored_smoke);
        assert_eq!(back.emitters[0].smoke_color, [1.2, 0.25, 0.2]);
        // Tint clamps to 0..=2.
        p.emitters[0].smoke_color = [3.0, -1.0, 0.5];
        p.clamp();
        assert_eq!(p.emitters[0].smoke_color, [2.0, 0.0, 0.5]);
        // Animatable tint components evaluate + set (not offered in
        // the picker, per the v0.11.2 panel revert — evaluation only).
        let mut p = Params::default();
        assert!(p.set_field_value("emitter0.smoke_color.r", 0.3));
        assert_eq!(p.field_value("emitter0.smoke_color.r"), Some(0.3));
        assert!(!p.set_field_value("emitter0.smoke_color.x", 0.3));
    }

    #[test]
    fn explosion_state_integrals_match_configured_totals() {
        // Issue #35 v2: per-substep weights integrate to the totals
        // (impulse/dv, core doses) independent of dt, and every
        // envelope is compact (zero outside its window).
        let mut p = Params::default();
        p.explosions = vec![Explosion {
            ignition_frame: 0,
            ..Explosion::default()
        }];
        for dt in [1.0 / 240.0, 1.0 / 60.0, 1.0 / 24.0] {
            let (mut dv, mut ring, mut fuel, mut smoke, mut temp) = (0.0, 0.0, 0.0, 0.0, 0.0);
            let mut t = 0.0;
            while t < 3.0 {
                if let Some(st) = p.explosion_state(0, t + dt * 0.5, dt) {
                    dv += st.dv_shell;
                    ring += st.dv_ring;
                    fuel += st.fuel_step;
                    smoke += st.smoke_step;
                    temp += st.temp_step;
                }
                t += dt;
            }
            let e = &p.explosions[0];
            assert!(
                (dv - e.impulse).abs() < 0.08 * e.impulse + 1e-4,
                "dt={dt} dv={dv}"
            );
            assert!((ring - e.ring_strength).abs() < 0.08 * e.ring_strength + 1e-4);
            // Fuel includes the afterburn dose on top of the core dose.
            // Dose tolerance is wider than impulse: at the coarsest dt
            // the sharp core envelope (tau = core_duration/4) is
            // midpoint-sampled under-resolved (~6-10% under-delivery).
            let fuel_total = e.fuel + e.afterburn;
            assert!(
                (fuel - fuel_total).abs() < 0.12 * fuel_total + 1e-4,
                "dt={dt} fuel={fuel}"
            );
            assert!(
                (smoke - e.smoke).abs() < 0.12 * e.smoke + 1e-4,
                "dt={dt} smoke={smoke}"
            );
            // Temp = core dose + 0.55 * afterburn.
            let temp_total = e.temp + 0.55 * e.afterburn;
            assert!(
                (temp - temp_total).abs() < 0.12 * temp_total + 1e-4,
                "dt={dt} temp={temp}"
            );
        }
    }

    #[test]
    fn explosion_state_gating_front_and_legacy_json() {
        let mut p = Params::default();
        // Legacy/default Params serialize no explosions key.
        let text = p.to_json();
        assert!(!text.contains("explosions"));
        let back = Params::from_json(&text).expect("legacy JSON");
        assert!(back.explosions.is_empty());
        p.explosions = vec![Explosion {
            ignition_frame: 60,
            ..Explosion::default()
        }];
        // Before ignition (fps default 60 -> ignition at t=1s): off.
        assert!(p.explosion_state(0, 0.5, 1.0 / 60.0).is_none());
        // At ignition the front is the core radius, then decelerates:
        // R(t) grows monotonically with shrinking increments.
        let r0 = p
            .explosion_state(0, 1.0 + 1e-6, 1e-4)
            .expect("active at ignition")
            .front_radius;
        assert!((r0 - p.explosions[0].radius).abs() < 0.02, "r0={r0}");
        let mut p2 = Params::default();
        p2.explosions = vec![Explosion {
            ignition_frame: 0,
            impulse: 0.0,
            ring_strength: 0.0,
            fuel: 0.0,
            smoke: 0.0,
            temp: 0.0,
            ring_smoke: 1.0,
            afterburn: 0.0,
            ..Explosion::default()
        }];
        let times = [0.1, 0.3, 0.5, 0.65];
        let radii: Vec<f32> = times
            .iter()
            .map(|&t| {
                p2.explosion_state(0, t, 1e-4)
                    .expect("shell active")
                    .front_radius
            })
            .collect();
        for w in radii.windows(2) {
            assert!(w[1] > w[0], "front must expand: {radii:?}");
        }
        let steps: Vec<f32> = radii.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(
            steps[0] > steps[1] && steps[1] > steps[2],
            "front must decelerate: {steps:?}"
        );
        // Disabled / zero-dose blasts never dispatch.
        p.explosions[0].enabled = false;
        assert!(p.explosion_state(0, 1.01, 1.0 / 60.0).is_none());
        // Clamp ranges.
        p.explosions[0].enabled = true;
        p.explosions[0].radius = 99.0;
        p.explosions[0].impulse = -5.0;
        p.clamp();
        assert_eq!(p.explosions[0].radius, 3.0);
        assert_eq!(p.explosions[0].impulse, 0.0);
        // Animatable evaluation (offered subset + evaluatable rest).
        assert!(p.is_animatable_field("explosion0.impulse"));
        assert!(p.set_field_value("explosion0.impulse", 3.5));
        assert_eq!(p.field_value("explosion0.impulse"), Some(3.5));
        assert!(p.set_field_value("explosion0.shock_decay", 0.9));
        assert!(!p.is_animatable_field("explosion0.shock_decay"));
        assert!(!p.set_field_value("explosion0.ignition_frame", 3.0));
    }

    #[test]
    fn domain_faces_default_omitted_and_roundtrip() {
        // Issue #10: all-Wall is the default and serializes away so
        // shipped preset files stay byte-identical.
        let p = Params::default();
        assert!(!p.bc_active());
        let text = p.to_json();
        assert!(!text.contains("domain_faces"));
        let back = Params::from_json(&text).expect("legacy JSON");
        assert_eq!(back.domain_faces, [DomainFace::Wall; 6]);
        // Non-default faces round-trip and activate BC mode.
        let mut p = Params::default();
        p.domain_faces = [
            DomainFace::Wall,
            DomainFace::Open,
            DomainFace::Reflect,
            DomainFace::Open,
            DomainFace::Wall,
            DomainFace::Reflect,
        ];
        assert!(p.bc_active());
        let back = Params::from_json(&p.to_json()).expect("bc JSON");
        assert_eq!(back.domain_faces, p.domain_faces);
        assert_eq!(DomainFace::Wall.code(), 0.0);
        assert_eq!(DomainFace::Open.code(), 1.0);
        assert_eq!(DomainFace::Reflect.code(), 2.0);
    }

    #[test]
    fn old_preset_json_without_sun_direction_loads() {
        // Preset files saved before `sun_direction` existed must still
        // load with the former hard-coded direction.
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("sun_direction");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert_eq!(back.sun_direction, [-0.45, 0.75, -0.40]);
    }

    #[test]
    fn sun_direction_clamp_resets_only_degenerate_vectors() {
        let mut p = Params::default();
        p.sun_direction = [0.0, 0.0, 0.0];
        p.clamp();
        assert_eq!(p.sun_direction, [-0.45, 0.75, -0.40]);
        // Non-unit magnitudes are preserved (shader normalizes; a
        // component clamp would distort the direction).
        p.sun_direction = [2.0, 1.0, 0.0];
        p.clamp();
        assert_eq!(p.sun_direction, [2.0, 1.0, 0.0]);
    }

    #[test]
    fn old_preset_json_without_emitter_shape_loads() {
        // Emitter objects saved before shapes existed must load as the
        // legacy disc with the default height.
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let emitters = value
            .as_object_mut()
            .unwrap()
            .get_mut("emitters")
            .unwrap()
            .as_array_mut()
            .unwrap();
        for e in emitters.iter_mut() {
            e.as_object_mut().unwrap().remove("shape");
            e.as_object_mut().unwrap().remove("height");
        }
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert_eq!(back.emitters[0].shape, EmitterShape::Disc);
        assert!((back.emitters[0].height - 0.9).abs() < 1e-6);
    }

    #[test]
    fn old_preset_json_without_fps_loads() {
        // Preset files saved before `fps` existed must load at 60 fps
        // (the former hard-coded cadence).
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("fps");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert!((back.fps - 60.0).abs() < 1e-6);
    }

    #[test]
    fn fps_clamp_and_frame_dt() {
        let mut p = Params::default();
        assert!((p.frame_dt() - 1.0 / 60.0).abs() < 1e-9);
        p.fps = 24.0;
        assert!((p.frame_dt() - 1.0 / 24.0).abs() < 1e-9);
        p.fps = 0.0;
        p.clamp();
        assert!((p.fps - 60.0).abs() < 1e-6, "degenerate fps resets to 60");
        p.fps = f32::NAN;
        assert!(
            (p.frame_dt() - 1.0 / 60.0).abs() < 1e-9,
            "frame_dt sanitizes NaN"
        );
        p.clamp();
        assert!((p.fps - 60.0).abs() < 1e-6);
        p.fps = 9999.0;
        p.clamp();
        assert!((p.fps - 240.0).abs() < 1e-6);
        p.loop_frames = 99999;
        p.clamp();
        assert_eq!(p.loop_frames, 3600);
    }

    #[test]
    fn old_preset_json_without_loop_frames_loads() {
        // Preset files saved before `loop_frames` existed load with
        // looping off (0).
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("loop_frames");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert_eq!(back.loop_frames, 0);
    }

    #[test]
    fn old_preset_json_without_forces_loads() {
        // Preset files saved before force objects existed load with an
        // empty list (stock behaviour).
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("forces");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert!(back.forces.is_empty());
    }

    #[test]
    fn forces_roundtrip_and_clamp() {
        let mut p = Params::default();
        p.forces.push(ForceObject::new(
            ForceKind::Vortex,
            [4.0, 2.5, 4.0],
            1.5,
            -10.0,
        ));
        p.forces[0].axis = [0.0, 0.0, 0.0];
        p.forces[0].axial_half_len = 2.0;
        p.clamp();
        assert_eq!(
            p.forces[0].axis,
            [0.0, 1.0, 0.0],
            "degenerate axis resets to +Y"
        );
        let back = Params::from_json(&p.to_json()).expect("roundtrip");
        assert_eq!(back.forces.len(), 1);
        assert_eq!(back.forces[0].kind, ForceKind::Vortex);
        assert!((back.forces[0].strength + 10.0).abs() < 1e-6);
        assert!((back.forces[0].axial_half_len - 2.0).abs() < 1e-6);
        // Line kind: serializes as "line", round-trips all fields.
        let line_json = r#"{"enabled":true,"type":"line","position":[4,2,4],"radius":1.5,"strength":20,"axis":[1,0,0],"axial_half_len":3}"#;
        let line: ForceObject = serde_json::from_str(line_json).unwrap();
        assert_eq!(line.kind, ForceKind::Line);
        assert_eq!(line.kind.code(), 2.0);
        let lt = serde_json::to_string(&line).unwrap();
        assert!(lt.contains("\"line\""), "serialized as \"line\": {lt}");
        assert!((line.axial_half_len - 3.0).abs() < 1e-6);
        for _ in 0..20 {
            p.forces.push(ForceObject::default());
        }
        p.clamp();
        assert_eq!(p.forces.len(), MAX_FORCES);
    }

    #[test]
    fn old_preset_json_without_colliders_loads() {
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("colliders");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert!(back.colliders.is_empty());
    }

    #[test]
    fn colliders_roundtrip_and_clamp() {
        let mut p = Params::default();
        let mut sphere = Collider::default();
        sphere.kind = ColliderKind::Sphere;
        sphere.radius = 1.15;
        sphere.friction = 0.25;
        sphere.subtract_smoke = true;
        sphere.subtract_flame = true;
        let mut plane = Collider::default();
        plane.kind = ColliderKind::Plane;
        plane.position = [4.0, 6.0, 4.0];
        plane.normal = [0.0, -1.0, 0.0];
        p.colliders = vec![sphere, plane];
        let back = Params::from_json(&p.to_json()).expect("roundtrip");
        assert_eq!(back.colliders.len(), 2);
        assert_eq!(back.colliders[0].kind, ColliderKind::Sphere);
        assert!((back.colliders[0].radius - 1.15).abs() < 1e-6);
        assert_eq!(back.colliders[1].kind, ColliderKind::Plane);
        assert_eq!(back.colliders[1].normal, [0.0, -1.0, 0.0]);
        // Subtractive flags round-trip (issue #33); untouched collider
        // defaults to both off.
        assert!(back.colliders[0].subtract_smoke);
        assert!(back.colliders[0].subtract_flame);
        assert!(!back.colliders[1].subtract_smoke);
        assert!(!back.colliders[1].subtract_flame);
        // Degenerate normal resets; caps enforced.
        p.colliders[1].normal = [0.0, 0.0, 0.0];
        p.colliders[0].radius = 99.0;
        for _ in 0..20 {
            p.colliders.push(Collider::default());
        }
        p.clamp();
        assert_eq!(p.colliders.len(), MAX_COLLIDERS);
        assert_eq!(p.colliders[1].normal, [0.0, 1.0, 0.0]);
        assert!(p.colliders[0].radius <= 4.0);
    }

    #[test]
    fn collider_json_without_subtract_flags_loads_false() {
        // Legacy collider objects (pre-#33) have no subtract fields.
        let mut p = Params::default();
        let mut c = Collider::default();
        c.subtract_smoke = true;
        c.subtract_flame = true;
        p.colliders = vec![c];
        let mut value: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
        let obj = value["colliders"][0].as_object_mut().unwrap();
        obj.remove("subtract_smoke");
        obj.remove("subtract_flame");
        let back = Params::from_json(&value.to_string()).expect("legacy collider JSON");
        assert_eq!(back.colliders.len(), 1);
        assert!(!back.colliders[0].subtract_smoke);
        assert!(!back.colliders[0].subtract_flame);
    }

    #[test]
    fn legacy_json_without_domain_or_outlines_loads_defaults() {
        // Pre-#31/#32 preset JSONs lack both fields entirely.
        let mut value: serde_json::Value =
            serde_json::from_str(&Params::default().to_json()).unwrap();
        let obj = value.as_object_mut().unwrap();
        obj.remove("domain_size");
        obj.remove("show_object_outlines");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert_eq!(back.domain_size, DOMAIN_SIZE);
        assert!(
            back.show_object_outlines,
            "outlines default ON (editor aid)"
        );
    }

    #[test]
    fn domain_clamp_and_sanitized_accessor() {
        let mut p = Params::default();
        p.domain_size = f32::NAN;
        assert_eq!(p.domain(), DOMAIN_SIZE, "degenerate -> default");
        p.clamp();
        assert_eq!(p.domain_size, DOMAIN_SIZE);
        p.domain_size = 100.0;
        assert_eq!(p.domain(), DOMAIN_MAX);
        p.clamp();
        assert_eq!(p.domain_size, DOMAIN_MAX);
        p.domain_size = 0.5;
        p.clamp();
        assert_eq!(p.domain_size, DOMAIN_MIN);
        // Object ranges follow the clamped domain.
        p.domain_size = 4.0;
        p.emitters[0].position = [99.0, 99.0, 99.0];
        p.clamp();
        assert_eq!(p.emitters[0].position, [5.0, 4.0, 5.0]);
    }

    #[test]
    fn vdb_options_roundtrip_legacy_and_clamp() {
        // Round-trip non-defaults.
        let mut p = Params::default();
        p.vdb_axis = "yup".into();
        p.vdb_velocity = true;
        p.vdb_unit_scale = 0.01;
        p.vdb_threshold = 0.25;
        let back = Params::from_json(&p.to_json()).expect("vdb options JSON");
        assert!(back.vdb_y_up());
        assert!(back.vdb_velocity);
        assert_eq!(back.vdb_unit_scale, 0.01);
        assert_eq!(back.vdb_threshold, 0.25);
        // Legacy JSON without the fields loads the v0.9 defaults.
        let mut value: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
        let obj = value.as_object_mut().unwrap();
        obj.remove("vdb_axis");
        obj.remove("vdb_velocity");
        obj.remove("vdb_unit_scale");
        obj.remove("vdb_threshold");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert_eq!(back.vdb_axis, "blender_zup");
        assert!(!back.vdb_velocity);
        assert_eq!(back.vdb_unit_scale, 1.0);
        assert_eq!(back.vdb_threshold, 0.0);
        // Clamp normalization: unknown axis, degenerate scale/threshold.
        let mut q = Params::default();
        q.vdb_axis = "maya".into();
        q.vdb_unit_scale = 0.0;
        q.vdb_threshold = 5.0;
        q.clamp();
        assert_eq!(q.vdb_axis, "blender_zup");
        assert_eq!(q.vdb_unit_scale, 1.0);
        assert_eq!(q.vdb_threshold, 1.0);
        q.vdb_unit_scale = f32::NAN;
        assert_eq!(q.vdb_unit_scale_sanitized(), 1.0);
    }

    #[test]
    fn render_pass_and_pack_roundtrip_legacy_and_clamp() {
        // Id mapping mirrors render.wgsl.
        assert_eq!(render_pass_id_for("beauty"), 0);
        assert_eq!(render_pass_id_for("depth"), 1);
        assert_eq!(render_pass_id_for("smoke_mask"), 2);
        assert_eq!(render_pass_id_for("flame_mask"), 3);
        assert_eq!(render_pass_id_for("emissive"), 4);
        assert_eq!(render_pass_id_for("temperature"), 5);
        assert_eq!(render_pass_id_for("banana"), 0);
        assert_eq!(pass_channel_id_for("off"), 0);
        assert_eq!(pass_channel_id_for("depth"), 1);
        assert_eq!(pass_channel_id_for("alpha"), 5);
        assert_eq!(
            pass_channel_id_for("emissive"),
            0,
            "emissive is not packable"
        );
        // Round-trip.
        let mut p = Params::default();
        p.render_pass = "depth".into();
        p.pass_pack = vec![
            "depth".into(),
            "flame_mask".into(),
            "smoke_mask".into(),
            "alpha".into(),
        ];
        let back = Params::from_json(&p.to_json()).expect("pass JSON");
        assert_eq!(back.render_pass_id(), 1);
        assert_eq!(back.pass_pack.len(), 4);
        // Legacy JSON without the fields defaults to beauty/unpacked.
        let mut value: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
        let obj = value.as_object_mut().unwrap();
        obj.remove("render_pass");
        obj.remove("pass_pack");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert_eq!(back.render_pass, "beauty");
        assert!(back.pass_pack.is_empty());
        // Clamp: unknown pass -> beauty; pack filters unknowns, max 4.
        let mut q = Params::default();
        q.render_pass = "banana".into();
        q.pass_pack = vec![
            "depth".into(),
            "banana".into(),
            "alpha".into(),
            "off".into(),
            "temperature".into(),
            "flame_mask".into(),
        ];
        q.clamp();
        assert_eq!(q.render_pass, "beauty");
        assert_eq!(
            q.pass_pack,
            vec![
                "depth".to_string(),
                "alpha".to_string(),
                "off".to_string(),
                "temperature".to_string()
            ]
        );
    }

    #[test]
    fn old_preset_json_without_point_lights_loads() {
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("point_lights");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert!(back.point_lights.is_empty());
    }

    #[test]
    fn point_lights_roundtrip_and_clamp() {
        let mut p = Params::default();
        p.point_lights
            .push(PointLight::new([2.0, 5.0, 2.0], [1.0, 0.4, 0.1], 6.0, 10.0));
        p.point_lights[0].range = 999.0;
        p.point_lights[0].intensity = 99.0;
        p.point_lights[0].color = [2.0, -1.0, 0.5];
        p.clamp();
        assert!(p.point_lights[0].range <= 16.0);
        assert!(p.point_lights[0].intensity <= 8.0);
        assert_eq!(p.point_lights[0].color, [1.5, 0.0, 0.5]);
        let back = Params::from_json(&p.to_json()).expect("roundtrip");
        assert_eq!(back.point_lights.len(), 1);
        assert_eq!(back.point_lights[0].position, [2.0, 5.0, 2.0]);
        for _ in 0..20 {
            p.point_lights.push(PointLight::default());
        }
        p.clamp();
        assert_eq!(p.point_lights.len(), MAX_POINT_LIGHTS);
    }

    #[test]
    fn old_preset_json_without_seed_loads() {
        // Preset files saved before `seed` existed must load with the
        // legacy default texture (seed 0).
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("seed");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert_eq!(back.seed, 0);
    }

    #[test]
    fn old_preset_json_without_smoke_shadow_loads() {
        // Preset files saved before `smoke_shadow` existed must still load.
        let text = Params::default().to_json();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("smoke_shadow");
        let back = Params::from_json(&value.to_string()).expect("legacy JSON");
        assert!((back.smoke_shadow - 0.7).abs() < 1e-6);
    }

    #[test]
    fn old_preset_json_without_tags_category_loads() {
        let text = serde_json::to_string(&builtin_presets()[0]).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value.as_object_mut().unwrap().remove("tags");
        value.as_object_mut().unwrap().remove("category");
        let back: Preset = serde_json::from_str(&value.to_string()).expect("legacy JSON");
        assert!(back.tags.is_empty());
        assert_eq!(back.category, "");
        assert_eq!(category_label(&back), "Uncategorised");
    }

    #[test]
    fn builtin_presets_have_tags_and_categories() {
        let presets = builtin_presets();
        assert_eq!(presets.len(), 12);
        for p in &presets {
            assert!(!p.category.is_empty(), "{} needs a category", p.name);
            assert!(!p.tags.is_empty(), "{} needs tags", p.name);
        }
        assert_eq!(presets[7].name, "Twin Jets");
    }

    #[test]
    fn filter_preset_indices_matches_query_and_category() {
        let presets = builtin_presets();
        let idx = |q: &str, c: Option<&str>| filter_preset_indices(&presets, q, c);
        let all: Vec<usize> = (0..presets.len()).collect();
        assert_eq!(idx("", None), all);
        assert_eq!(idx("   ", None), all, "whitespace-only query matches all");
        // Tag-only match, case-insensitive.
        assert_eq!(idx("SMOKE-FREE", None), vec![1, 6]);
        // Multi-token AND across fields (name + tag/description).
        assert_eq!(idx("blue industrial", None), vec![6]);
        // Category filter (case-insensitive, label-based).
        assert_eq!(idx("", Some("gas")), vec![1, 6]);
        assert_eq!(idx("", Some("GAS")), vec![1, 6]);
        assert_eq!(idx("blue", Some("Gas")), vec![1, 6]);
        assert_eq!(idx("blue", Some("Fire")), Vec::<usize>::new());
        // Category-token in query matches via category label.
        assert_eq!(idx("smoke", Some("Smoke")), vec![4, 5]);
        // No match.
        assert!(idx("zzz-no-match", None).is_empty());
    }

    #[test]
    fn merge_presets_replaces_in_place_and_appends() {
        let builtins = builtin_presets();
        let original_second = builtins[1].name.clone();
        let mut replacement = builtins[1].clone();
        replacement.description = "replaced".into();
        replacement.params.buoyancy = 9.0;
        let mut extra = builtins[0].clone();
        extra.name = "My Own Preset".into();
        let merged = merge_presets(builtins, vec![replacement, extra]);
        assert_eq!(merged.len(), 13);
        assert_eq!(
            merged[1].name, original_second,
            "replacement keeps its index"
        );
        assert_eq!(merged[1].description, "replaced");
        assert_eq!(merged[12].name, "My Own Preset", "new names append");
    }

    #[test]
    fn load_user_presets_clamps_and_normalizes() {
        let dir =
            std::env::temp_dir().join(format!("spectrum-preset-test-{}-clamp", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Full-Preset file with out-of-range params + messy tags.
        let mut p = builtin_presets()[0].clone();
        p.name = "Clamp Test".into();
        p.params.buoyancy = 1000.0;
        p.tags = vec!["  Fire ".into(), "FIRE".into(), "".into(), "Smoke".into()];
        p.category = "  Fire  ".into();
        std::fs::write(
            dir.join("clamp.json"),
            serde_json::to_string_pretty(&p).unwrap(),
        )
        .unwrap();
        let loaded = load_user_presets(std::slice::from_ref(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.len(), 1);
        assert!(
            loaded[0].params.buoyancy <= 16.0,
            "full-Preset path must clamp"
        );
        assert_eq!(
            loaded[0].tags,
            vec!["fire".to_string(), "smoke".to_string()]
        );
        assert_eq!(loaded[0].category, "Fire");
    }

    #[test]
    fn shipped_preset_files_match_builtins() {
        // Drift guard (issue #26): presets/*.json materialized by
        // `--dump-preset all` must equal the built-ins exactly.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("presets");
        for b in builtin_presets() {
            let file = root.join(format!("{}.json", b.name.replace(' ', "_")));
            let text = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("missing shipped preset {}: {e}", file.display()));
            let loaded: Preset = serde_json::from_str(&text)
                .unwrap_or_else(|e| panic!("parse {}: {e}", file.display()));
            assert_eq!(
                serde_json::to_value(&loaded).unwrap(),
                serde_json::to_value(&b).unwrap(),
                "{} drifted from builtin — rerun --dump-preset all",
                file.display()
            );
        }
    }

    #[test]
    fn shipped_preset_index_matches_builtins_and_files_exist() {
        // Drift guard (issue #26 phase 2): presets/index.json (pack
        // manifest from --dump-thumbs) must list exactly the built-ins
        // with matching category/tags, and every referenced preset +
        // thumbnail file must exist.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("presets");
        let text = std::fs::read_to_string(root.join("index.json"))
            .expect("presets/index.json — regenerate with --dump-thumbs presets/thumbs");
        // Windows checkouts (core.autocrlf) convert the file to CRLF;
        // the generator emits LF. Compare content modulo line endings.
        let text = text.replace("\r\n", "\n");
        let index: serde_json::Value = serde_json::from_str(&text).expect("index parses");
        assert_eq!(index["format"], "spectrum-preset-pack");
        assert_eq!(index["version"], 1);
        let entries = index["presets"].as_array().expect("presets array");
        let builtins = builtin_presets();
        assert_eq!(entries.len(), builtins.len(), "index lists every builtin");
        for (entry, b) in entries.iter().zip(&builtins) {
            assert_eq!(entry["name"], b.name);
            assert_eq!(entry["category"], b.category);
            assert_eq!(
                entry["tags"],
                serde_json::to_value(&b.tags).unwrap(),
                "{} tags drifted",
                b.name
            );
            let stem = preset_file_stem(&b.name);
            assert_eq!(entry["file"], format!("{stem}.json"));
            assert_eq!(entry["thumb"], format!("thumbs/{stem}.png"));
            assert!(
                root.join(format!("{stem}.json")).exists(),
                "missing preset file for {stem}"
            );
            assert!(
                root.join("thumbs").join(format!("{stem}.png")).exists(),
                "missing thumbnail for {stem} — regenerate with --dump-thumbs presets/thumbs"
            );
        }
        // The generator reproduces the shipped index byte-for-byte.
        assert_eq!(preset_index_json(&builtins) + "\n", text);
    }

    #[test]
    fn preset_names_are_unique_after_merge() {
        // Regression: Campfire appeared 3x (built-in + CWD presets/ +
        // exe-dir presets/ pointing at the same folder).
        let merged = all_presets();
        let mut names: Vec<String> = merged.iter().map(|p| p.name.to_lowercase()).collect();
        names.sort();
        names.dedup();
        assert_eq!(
            names.len(),
            merged.len(),
            "duplicate preset names in merged list"
        );
        assert_eq!(names.iter().filter(|n| *n == "campfire").count(), 1);
    }

    #[test]
    fn bundle_resources_dir_found_inside_app() {
        // Issue #6: the .dmg ships presets in Contents/Resources/, which
        // <exe-dir>/presets (Contents/MacOS/presets) never matches.
        let exe = std::path::Path::new("/Applications/Spectrum.app/Contents/MacOS/spectrum");
        assert_eq!(
            bundle_resources_presets_dir(exe),
            Some(std::path::PathBuf::from(
                "/Applications/Spectrum.app/Contents/Resources/presets"
            ))
        );
        assert!(is_in_app_bundle(exe));
    }

    #[test]
    fn bundle_helpers_reject_plain_binary_paths() {
        let exe = std::path::Path::new("/usr/local/bin/spectrum");
        assert_eq!(bundle_resources_presets_dir(exe), None);
        assert!(!is_in_app_bundle(exe));
        // A "MacOS" dir that is not <bundle>/Contents/MacOS must not resolve.
        let fake = std::path::Path::new("/tmp/MacOS/spectrum");
        assert_eq!(bundle_resources_presets_dir(fake), None);
    }

    #[test]
    fn emitter_cap_enforced() {
        let mut p = Params::default();
        for _ in 0..10 {
            p.emitters.push(Emitter::default());
        }
        p.clamp();
        assert_eq!(p.emitters.len(), MAX_EMITTERS);
    }

    #[test]
    fn path_sampling_endpoints_and_velocity() {
        let mut e = Emitter::default();
        assert!(e.sample_path(0.0, 60.0).is_none(), "static emitter");
        e.path = vec![
            PathKey {
                frame: 0,
                position: [1.0, 0.2, 1.0],
            },
            PathKey {
                frame: 10,
                position: [5.0, 0.2, 1.0],
            },
        ];
        let (p0, v0) = e.sample_path(0.0, 60.0).unwrap();
        assert_eq!(p0, [1.0, 0.2, 1.0]);
        assert_eq!(v0, [0.0; 3], "position holds before the first key");
        let (pm, vm) = e.sample_path(5.0, 60.0).unwrap();
        assert!((pm[0] - 3.0).abs() < 1e-5, "midpoint of a linear path");
        // 4 world units over 10 frames at 60 fps = 24 world/s.
        assert!((vm[0] - 24.0).abs() < 1e-4, "got vel {:?}", vm);
        let (p1, v1) = e.sample_path(20.0, 60.0).unwrap();
        assert_eq!(p1, [5.0, 0.2, 1.0]);
        assert_eq!(v1, [0.0; 3], "position holds after the last key");
    }

    #[test]
    fn path_clamp_sorts_dedups_and_keeps_last_key() {
        let mut p = Params::default();
        p.emitters[0].path = vec![
            PathKey {
                frame: 20,
                position: [2.0, 1.0, 2.0],
            },
            PathKey {
                frame: 10,
                position: [1.0, 1.0, 1.0],
            },
            PathKey {
                frame: 20,
                position: [3.0, 1.0, 3.0],
            },
        ];
        p.clamp();
        let keys = &p.emitters[0].path;
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].frame, 10);
        assert_eq!(keys[1].frame, 20);
        assert_eq!(keys[1].position, [3.0, 1.0, 3.0]);
    }

    #[test]
    fn keyframe_tracks_evaluate_and_leave_base_untouched() {
        let mut p = Params::default();
        p.flame_intensity = 2.0;
        p.tracks.push(ParamTrack {
            field: "flame_intensity".to_string(),
            keys: vec![
                Keyframe {
                    frame: 0,
                    value: 1.0,
                    interp: KeyInterp::Linear,
                },
                Keyframe {
                    frame: 10,
                    value: 5.0,
                    interp: KeyInterp::Linear,
                },
            ],
        });
        assert!((p.evaluated_at(-5.0).flame_intensity - 1.0).abs() < 1e-6);
        assert!((p.evaluated_at(0.0).flame_intensity - 1.0).abs() < 1e-6);
        assert!((p.evaluated_at(5.0).flame_intensity - 3.0).abs() < 1e-6);
        assert!((p.evaluated_at(10.0).flame_intensity - 5.0).abs() < 1e-6);
        assert!((p.evaluated_at(50.0).flame_intensity - 5.0).abs() < 1e-6);
        assert!(
            (p.flame_intensity - 2.0).abs() < 1e-6,
            "base params stay authored"
        );

        p.tracks[0].keys[0].interp = KeyInterp::Constant;
        assert!((p.evaluated_at(9.0).flame_intensity - 1.0).abs() < 1e-6);

        p.tracks[0].keys[0].interp = KeyInterp::Smooth;
        let smooth = p.evaluated_at(2.5).flame_intensity;
        assert!(
            smooth > 1.0 && smooth < 2.0,
            "smoothstep is below linear at t=0.25 (got {smooth})"
        );
    }

    #[test]
    fn add_key_replaces_same_frame_and_validates_field() {
        let mut p = Params::default();
        assert!(p.add_key("flame_intensity", 10, 5.0));
        assert!(p.add_key("flame_intensity", 0, 1.0));
        assert!(p.add_key("flame_intensity", 10, 7.0));
        let track = p
            .tracks
            .iter()
            .find(|t| t.field == "flame_intensity")
            .unwrap();
        assert_eq!(track.keys.len(), 2);
        assert_eq!(track.keys[0].frame, 0);
        assert_eq!(track.keys[1].frame, 10);
        assert!((track.keys[1].value - 7.0).abs() < 1e-6);
        assert!(p.add_key("emitter0.rate", 3, 2.0));
        assert!(p.add_key("emitter0.fuel", 3, 2.0));
        assert!(!p.add_key("emitter9.rate", 3, 2.0));
        assert!(!p.add_key("grid_res", 3, 32.0));
        assert!(!p.add_key("flame_intensity", 3, f32::NAN));
    }

    #[test]
    fn keyframe_offered_targets_match_original_panel_set() {
        let mut p = Params::default();
        p.forces.push(ForceObject::default());
        p.colliders.push(Collider::default());
        p.point_lights.push(PointLight::default());
        let fields = p.animatable_fields();
        // Offered for new keys: the original global scalars plus
        // per-emitter rate/fuel/smoke/temp/swirl/radius/height.
        for f in [
            "wind.y",
            "flame_intensity",
            "buoyancy",
            "emitter0.rate",
            "emitter0.radius",
        ] {
            assert!(fields.iter().any(|n| n == f), "missing offered field {f}");
            assert!(p.is_animatable_field(f), "not recognised: {f}");
        }
        // Broader targets from the brief expansion are no longer
        // offered, and new keys for them are rejected.
        for f in [
            "background.g",
            "custom_fire_colors.2.b",
            "show_floor",
            "pressure_iters",
            "fire_palette",
            "emitter0.position.x",
            "force0.strength",
            "collider0.size.z",
            "light0.intensity",
        ] {
            assert!(
                !fields.iter().any(|n| n == f),
                "unexpected offered field {f}"
            );
            assert!(!p.is_animatable_field(f), "must reject new keys: {f}");
        }
        assert!(!p.is_animatable_field("light1.range"));
        assert!(!p.is_animatable_field("grid_res"));

        // Existing tracks for broader fields (e.g. authored before
        // the revert, or loaded from preset JSON) still evaluate;
        // authored params stay untouched.
        let mut edits: Vec<(&str, f32)> = vec![
            ("wind.y", 2.5),
            ("background.g", 0.4),
            ("custom_fire_colors.2.b", 0.9),
            ("show_floor", 0.0),
            ("pressure_iters", 8.0),
            ("fire_palette", 3.0),
            ("emitter0.position.x", 6.0),
            ("force0.strength", 42.0),
            ("collider0.size.z", 3.5),
            ("light0.intensity", 4.0),
            ("light0.color.g", 0.25),
        ];
        for (field, value) in edits.drain(..) {
            // Push tracks directly: add_key now rejects these fields
            // for new authoring, but evaluation must still apply them.
            p.tracks.push(ParamTrack {
                field: field.to_string(),
                keys: vec![Keyframe {
                    frame: 10,
                    value,
                    interp: KeyInterp::Linear,
                }],
            });
        }
        let e = p.evaluated_at(10.0);
        assert!((e.wind[1] - 2.5).abs() < 1e-6);
        assert!((e.background[1] - 0.4).abs() < 1e-6);
        assert!((e.custom_fire_colors[2][2] - 0.9).abs() < 1e-6);
        assert!(!e.show_floor);
        assert_eq!(e.pressure_iters, 8);
        assert_eq!(e.fire_palette, 3);
        assert!((e.emitters[0].position[0] - 6.0).abs() < 1e-6);
        assert!((e.forces[0].strength - 42.0).abs() < 1e-6);
        assert!((e.colliders[0].size[2] - 3.5).abs() < 1e-6);
        assert!((e.point_lights[0].intensity - 4.0).abs() < 1e-6);
        assert!((e.point_lights[0].color[1] - 0.25).abs() < 1e-6);
        assert!((p.wind[1]).abs() < 1e-6, "base unchanged");
    }

    #[test]
    fn evaluated_without_tracks_is_a_plain_clone() {
        let mut p = Params::default();
        p.tracks.clear();
        let e = p.evaluated_at(123.0);
        assert_eq!(p.to_json(), e.to_json());
    }

    #[test]
    fn legacy_json_without_animation_fields_loads() {
        let p = Params::default();
        let mut value = serde_json::to_value(&p).unwrap();
        let obj = value.as_object_mut().unwrap();
        obj.remove("loop_mode");
        obj.remove("loop_blend_frames");
        obj.remove("tracks");
        let emitter = obj["emitters"][0].as_object_mut().unwrap();
        emitter.remove("path");
        emitter.remove("path_inherit_velocity");
        let back: Params = serde_json::from_value(value).unwrap();
        assert_eq!(back.loop_mode, LoopMode::Repeat);
        assert_eq!(back.loop_blend_frames, 12);
        assert!(back.tracks.is_empty());
        assert!(back.emitters[0].path.is_empty());
        assert!((back.emitters[0].path_inherit_velocity - 1.0).abs() < 1e-6);
    }

    #[test]
    fn path_tracks_and_loop_mode_json_roundtrip() {
        let mut p = Params::default();
        p.loop_frames = 48;
        p.loop_mode = LoopMode::Seamless;
        p.loop_blend_frames = 6;
        p.emitters[0].path = vec![PathKey {
            frame: 0,
            position: [1.0, 0.2, 1.0],
        }];
        p.add_key("emitter0.rate", 0, 0.0);
        p.add_key("emitter0.rate", 24, 3.0);
        let text = p.to_json();
        let back = Params::from_json(&text).unwrap();
        assert_eq!(back.loop_mode, LoopMode::Seamless);
        assert_eq!(back.loop_blend_frames, 6);
        assert_eq!(back.emitters[0].path.len(), 1);
        assert_eq!(back.emitters[0].path[0].position, [1.0, 0.2, 1.0]);
        assert_eq!(back.tracks.len(), 1);
        assert_eq!(back.tracks[0].keys.len(), 2);
        assert!((back.evaluated_at(12.0).emitters[0].rate - 1.5).abs() < 1e-6);
    }

    #[test]
    fn loop_mode_parses_and_clamps() {
        assert_eq!(LoopMode::parse("REPEAT"), Some(LoopMode::Repeat));
        assert_eq!(LoopMode::parse("seamless"), Some(LoopMode::Seamless));
        assert_eq!(LoopMode::parse("nope"), None);
        let mut p = Params::default();
        p.loop_blend_frames = 9999;
        p.clamp();
        assert_eq!(p.loop_blend_frames, 120);
    }
}
