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
        }
    }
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
            show_floor: true,
            show_bounds: false,
            show_object_outlines: true,
            auto_quality: true,
            emitters: vec![Emitter::default()],
            forces: Vec::new(),
            colliders: Vec::new(),
            point_lights: Vec::new(),
            vdb_axis: default_vdb_axis(),
            vdb_velocity: false,
            vdb_unit_scale: default_vdb_unit_scale(),
            vdb_threshold: 0.0,
            render_pass: default_render_pass(),
            pass_pack: Vec::new(),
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
        }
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
        assert_eq!(presets.len(), 8);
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
        assert_eq!(merged.len(), 9);
        assert_eq!(
            merged[1].name, original_second,
            "replacement keeps its index"
        );
        assert_eq!(merged[1].description, "replaced");
        assert_eq!(merged[8].name, "My Own Preset", "new names append");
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
}
