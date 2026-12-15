//! GPU engine: stable-fluids simulation (compute shaders on 3D textures)
//! and the raymarched volume renderer.  One wgpu device serves both the
//! windowed UI and the headless CLI renderer.
//!
//! Simulation fields (rgba16float 3D textures, ping-ponged):
//!   velocity  xyz = velocity (world units/s)
//!   scalars   x = smoke density, y = fuel, z = temperature
//!   pressure  x = pressure (Jacobi warm-start persists across steps)

use crate::cache::FrameSnapshot;
use crate::camera::CameraRig;
use crate::params::{
    LoopMode, MAX_COLLIDERS, MAX_EMITTERS, MAX_EXPLOSIONS, MAX_FORCES, MAX_POINT_LIGHTS, Params,
};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::mpsc;

const FIELD_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const NOISE_RES: u32 = 128;

// ---- uniform blocks (must mirror the WGSL layouts exactly) ----

#[repr(C)]
#[derive(Clone, Copy)]
struct SimUniform {
    grid_dt: [f32; 4],
    grid_dim: [u32; 4],
    buoy_drag: [f32; 4],
    turb_wind: [f32; 4],
    decay: [f32; 4],
    burn: [f32; 4],
    emitters: [[f32; 4]; MAX_EMITTERS * 4],
    /// Force objects (issue #9), 3 vec4 rows each — see sim_common.wgsl.
    /// Trailing append: existing offsets unchanged from v0.5.0.
    forces: [[f32; 4]; MAX_FORCES * 3],
    /// Analytic colliders (issue #10), 3 vec4 rows each — trailing
    /// append after `forces` (layout test pins offsets).
    colliders: [[f32; 4]; MAX_COLLIDERS * 3],
    /// Per-collider subtractive flags (issue #33): [subtract_smoke,
    /// subtract_flame, spare, spare] — trailing append after
    /// `colliders` so existing offsets stay put.
    collider_flags: [[f32; 4]; MAX_COLLIDERS],
}

/// Seamless-loop crossfade uniform (issue #11), mirrors blend.wgsl.
#[repr(C)]
#[derive(Clone, Copy)]
struct BlendUniform {
    grid: [u32; 4],
    misc: [f32; 4],
}

/// Explosion uniform (issue #35), mirrors explosion.wgsl.
#[repr(C)]
#[derive(Clone, Copy)]
struct ExplosionUniform {
    grid_dt: [f32; 4],
    grid_dim: [u32; 4],
    /// 2 explosions x 4 rows (see shader header).
    rows: [[f32; 4]; MAX_EXPLOSIONS * 4],
}

/// Per-face boundary uniform (issue #10), mirrors boundary.wgsl.
#[repr(C)]
#[derive(Clone, Copy)]
struct BcUniform {
    grid_dt: [f32; 4],
    grid_dim: [u32; 4],
    /// [x-, x+, y-, y+] face codes (0 wall, 1 open, 2 reflect).
    faces: [f32; 4],
    /// [z-, z+, spare, spare].
    faces2: [f32; 4],
    /// [smoke diss, fuel diss, temp cooling, spare].
    decay_burn: [f32; 4],
    /// [burn rate, heat release, smoke yield, spare].
    burn_row: [f32; 4],
}

/// Colored-smoke tint uniform (issue #25), mirrors color.wgsl.
#[repr(C)]
#[derive(Clone, Copy)]
struct ColorUniform {
    grid_dt: [f32; 4],
    grid_dim: [u32; 4],
    /// 4 emitters x 2 rows: [pos.xyz, radius]
    /// [smoke*rate*2.2*dt, enabled, shape code, height].
    emitters: [[f32; 4]; MAX_EMITTERS * 2],
    /// Per-emitter tint rgb (w unused).
    colors: [[f32; 4]; MAX_EMITTERS],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RenderUniform {
    cam_pos: [f32; 4],
    cam_fwd: [f32; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    viewport: [f32; 4],
    fire_a: [f32; 4],
    fire_b: [f32; 4],
    smoke_col: [f32; 4],
    detail_bg: [f32; 4],
    bg_color: [f32; 4],
    /// x: ortho flag (0/1), y: ortho half-height at the target, z/w unused
    misc: [f32; 4],
    /// Custom flame ramp stops 0..5: rgb used, w unused.
    custom0: [f32; 4],
    custom1: [f32; 4],
    custom2: [f32; 4],
    custom3: [f32; 4],
    custom4: [f32; 4],
    /// xyz: direction TO the sun (host-normalized at pack time), w unused.
    sun_dir: [f32; 4],
    /// x: active (host-compacted) point-light count, yzw spare
    /// (y reserved for a future point-shadow strength).
    point_meta: [f32; 4],
    /// 2 vec4 rows per point light: [pos.xyz, intensity] [color.rgb, range].
    point_lights: [[f32; 4]; MAX_POINT_LIGHTS * 2],
    /// Render pass / packing output selector (issue #16/#17), trailing
    /// append: x = pass id (0 beauty, 1 depth, 2 smoke mask, 3 flame
    /// mask, 4 emissive, 5 temperature), y = pack mode (0/1),
    /// z = linear HDR pre-tonemap (issue #17 EXR), w spare.
    pass_cfg: [f32; 4],
    /// Packed channel sources (issue #16 phase 2): pass_channel_id
    /// per output channel r/g/b/a (0 = off). All zero when unpacked.
    pack_ch: [f32; 4],
}

fn write_uniform<T>(queue: &wgpu::Queue, buffer: &wgpu::Buffer, value: &T) {
    let bytes = unsafe {
        std::slice::from_raw_parts(value as *const T as *const u8, std::mem::size_of::<T>())
    };
    queue.write_buffer(buffer, 0, bytes);
}

/// Sub-step count for a frame: at least the user's `want`, raised so
/// no sub-step exceeds the solver's stable 0.05 s. Previously the
/// excess was silently truncated by a clamp (e.g. fps=12 with
/// substeps=1 advanced only 0.05 s per 1/12 s frame); at default
/// cadence (substeps=2, dt≈0.008–0.033 s) this is provably unchanged.
fn effective_substeps(frame_dt: f32, want: u32) -> u32 {
    let want = want.max(1);
    if frame_dt.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return want;
    }
    let by_dt = (frame_dt / 0.05).ceil() as u32;
    want.max(by_dt).max(1)
}

/// Crossfade weight for seamless loops (issue #11): `None` outside the
/// blend window, otherwise 1/blend ..= (blend-1)/blend. The step that
/// reaches `cycle == len` restores the snapshot instead (t = 1).
fn loop_blend_t(cycle: u64, len: u32, blend: u32) -> Option<f32> {
    let len = len as u64;
    let blend = (blend as u64).min(len.saturating_sub(1));
    if blend == 0 || cycle >= len || cycle <= len - blend {
        return None;
    }
    Some((cycle - (len - blend)) as f32 / blend as f32)
}

/// Normalize a direction in f64 (returns `fallback` for degenerate /
/// non-finite input). Host-side normalization keeps packed directions
/// stable across backends (see the sun pack site below).
fn normalize3_f64(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let len2 = v[0] as f64 * v[0] as f64 + v[1] as f64 * v[1] as f64 + v[2] as f64 * v[2] as f64;
    if !len2.is_finite() || len2 < 1e-12 {
        return fallback;
    }
    let inv = 1.0 / len2.sqrt();
    [
        (v[0] as f64 * inv) as f32,
        (v[1] as f64 * inv) as f32,
        (v[2] as f64 * inv) as f32,
    ]
}

/// Compact enabled, sane point lights into uniform rows (issue #15).
/// GUI live edits bypass `Params::clamp()`, so non-finite values and
/// non-positive ranges are skipped here (pack-site defence, same
/// posture as the sun guard). Returns (rows, active_count).
fn pack_point_lights(params: &Params) -> ([[f32; 4]; MAX_POINT_LIGHTS * 2], u32) {
    let mut rows = [[0.0f32; 4]; MAX_POINT_LIGHTS * 2];
    let mut n: u32 = 0;
    for l in params.point_lights.iter().take(MAX_POINT_LIGHTS) {
        if !l.enabled {
            continue;
        }
        let sane = l
            .position
            .iter()
            .chain(l.color.iter())
            .all(|v| v.is_finite())
            && l.intensity.is_finite()
            && l.range.is_finite()
            && l.range > 0.0;
        if !sane {
            continue;
        }
        let b = n as usize * 2;
        rows[b] = [l.position[0], l.position[1], l.position[2], l.intensity];
        rows[b + 1] = [l.color[0], l.color[1], l.color[2], l.range];
        n += 1;
    }
    (rows, n)
}

/// Per-collider subtractive flags (issue #33), one row per collider in
/// `Params` order: [subtract_smoke, subtract_flame, 0, 0]. The shader
/// additionally gates on the collider's enabled slot, so disabled
/// colliders need no special packing here.
fn pack_collider_flags(params: &Params) -> [[f32; 4]; MAX_COLLIDERS] {
    let mut rows = [[0.0f32; 4]; MAX_COLLIDERS];
    for (i, c) in params.colliders.iter().take(MAX_COLLIDERS).enumerate() {
        rows[i] = [
            if c.subtract_smoke { 1.0 } else { 0.0 },
            if c.subtract_flame { 1.0 } else { 0.0 },
            0.0,
            0.0,
        ];
    }
    rows
}

/// True when any enabled collider within the cap subtracts smoke or
/// flame (issue #33) — gates the collider_subtract dispatch so the
/// default command stream is unchanged.
fn any_subtractive_collider(params: &Params) -> bool {
    params
        .colliders
        .iter()
        .take(MAX_COLLIDERS)
        .any(|c| c.enabled && (c.subtract_smoke || c.subtract_flame))
}

fn make_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn sampled_3d() -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D3,
        multisampled: false,
    }
}
fn storage_3d() -> wgpu::BindingType {
    wgpu::BindingType::StorageTexture {
        access: wgpu::StorageTextureAccess::WriteOnly,
        format: FIELD_FORMAT,
        view_dimension: wgpu::TextureViewDimension::D3,
    }
}
fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            has_dynamic_offset: false,
            min_binding_size: None,
            ty: wgpu::BufferBindingType::Uniform,
        },
        count: None,
    }
}
fn tex_entry(binding: u32, sampled: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: if sampled { sampled_3d() } else { storage_3d() },
        count: None,
    }
}
fn samp_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn sim_shader(pass: &str) -> String {
    format!(
        "{}\n{}",
        include_str!("shaders/sim_common.wgsl"),
        match pass {
            "forces" => include_str!("shaders/forces.wgsl"),
            "divergence" => include_str!("shaders/divergence.wgsl"),
            "pressure" => include_str!("shaders/pressure.wgsl"),
            "gradient" => include_str!("shaders/gradient.wgsl"),
            "object_forces" => include_str!("shaders/object_forces.wgsl"),
            "collider_vel" => include_str!("shaders/collider_vel.wgsl"),
            "collider_scal" => include_str!("shaders/collider_scal.wgsl"),
            "collider_subtract" => include_str!("shaders/collider_subtract.wgsl"),
            "advect" => include_str!("shaders/advect.wgsl"),
            "sources" => include_str!("shaders/sources.wgsl"),
            "clear" => include_str!("shaders/clear.wgsl"),
            _ => unreachable!(),
        }
    )
}

pub struct Engine {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_info: wgpu::AdapterInfo,

    sim_layout: wgpu::BindGroupLayout,
    sim_uniform: wgpu::Buffer,
    pipe_forces: wgpu::ComputePipeline,
    pipe_divergence: wgpu::ComputePipeline,
    pipe_pressure: wgpu::ComputePipeline,
    pipe_gradient: wgpu::ComputePipeline,
    pipe_object_forces: wgpu::ComputePipeline,
    pipe_collider_vel: wgpu::ComputePipeline,
    pipe_collider_scal: wgpu::ComputePipeline,
    pipe_collider_subtract: wgpu::ComputePipeline,
    pipe_advect_vel: wgpu::ComputePipeline,
    pipe_advect_scal: wgpu::ComputePipeline,
    pipe_sources: wgpu::ComputePipeline,
    pipe_clear: wgpu::ComputePipeline,
    /// Seamless-loop crossfade pass (issue #11), separate layout so the
    /// stock sim bind groups stay untouched.
    pipe_blend: wgpu::ComputePipeline,
    blend_layout: wgpu::BindGroupLayout,
    blend_uniform: wgpu::Buffer,
    /// 4 bind groups indexed by (velIn<<1)|scalIn; output is the other
    /// ping-pong slot.
    blend_bg: Vec<wgpu::BindGroup>,
    /// 8 bind groups indexed by (velIn<<2)|(scalIn<<1)|pressIn.
    sim_bg: Vec<wgpu::BindGroup>,

    // ---- colored-smoke tint field (issue #25; allocated lazily) ----
    pipe_color_advect: wgpu::ComputePipeline,
    pipe_color_emit: wgpu::ComputePipeline,
    pipe_color_clear: wgpu::ComputePipeline,
    color_layout: wgpu::BindGroupLayout,
    color_uniform: wgpu::Buffer,
    /// 8 bind groups indexed (velIn<<2)|(scalIn<<1)|colIn.
    color_bg: Vec<wgpu::BindGroup>,
    col: [Option<wgpu::Texture>; 2],
    cur_col: usize,
    // ---- per-face boundaries (issue #10; variant pass set) ----
    pipe_bc_boundary_vel: wgpu::ComputePipeline,
    pipe_bc_divergence: wgpu::ComputePipeline,
    pipe_bc_pressure: wgpu::ComputePipeline,
    pipe_bc_gradient: wgpu::ComputePipeline,
    pipe_bc_advect_vel: wgpu::ComputePipeline,
    pipe_bc_advect_scal: wgpu::ComputePipeline,
    pipe_bc_clear_pressure: wgpu::ComputePipeline,
    bc_layout: wgpu::BindGroupLayout,
    bc_uniform: wgpu::Buffer,
    /// 16 bind groups, same indexing as sim_bg; rebuilt in alloc_grid.
    bc_bg: Vec<wgpu::BindGroup>,
    /// BC mode last stepped with (pressure zeroed on toggle).
    bc_was_active: bool,
    // ---- explosions (issue #35; gated dispatches, own layout) ----
    pipe_explosion_vel: wgpu::ComputePipeline,
    pipe_explosion_scal: wgpu::ComputePipeline,
    explosion_layout: wgpu::BindGroupLayout,
    explosion_uniform: wgpu::Buffer,
    /// 4 bind groups indexed (velIn<<1)|scalIn; rebuilt in alloc_grid.
    explosion_bg: Vec<wgpu::BindGroup>,
    /// Tint textures hold a meaningful recorded tint (issue #25):
    /// set on allocation/stepping with the feature on and on
    /// tinted-snapshot restore; cleared by a step with the feature
    /// off (the tint would go stale against evolving scalars).
    color_live: bool,

    vel: [wgpu::Texture; 2],
    scal: [wgpu::Texture; 2],
    press: [wgpu::Texture; 2],
    div: wgpu::Texture,
    /// 1×1×1 scratch bound into the div slot a pass does not use, so the
    /// real divergence texture is never sampled+stored simultaneously.
    dummy_field: wgpu::Texture,
    noise_tex: wgpu::Texture,
    noise_view: wgpu::TextureView,
    clamp_samp: wgpu::Sampler,
    repeat_samp: wgpu::Sampler,

    pub grid_res: u32,
    /// Seed the current noise texture was generated with.
    pub current_seed: u32,
    cur_vel: usize,
    cur_scal: usize,
    cur_press: usize,
    pub sim_time: f32,
    /// Count of `step()` calls since reset (repeat-loop bound, #11).
    /// CPU-only; unlike `sim_time` it is exact under variable dt.
    pub sim_frame: u64,

    // ---- seamless-loop state (issue #11; textures allocated lazily) ----
    loop_vel: Option<wgpu::Texture>,
    loop_scal: Option<wgpu::Texture>,
    loop_press: Option<wgpu::Texture>,
    /// Loop-start tint snapshot (issue #25); allocated with the color
    /// field when seamless looping + colored smoke are combined.
    loop_col: Option<wgpu::Texture>,
    loop_snapshot_valid: bool,
    loop_snapshot_time: f32,
    loop_snapshot_frame: u64,
    /// Frames stepped since the current loop cycle began.
    loop_cycle: u64,
    /// (length, mode, blend frames) the current cycle was armed with;
    /// changing any of them re-arms the cycle from the current state.
    loop_cfg: Option<(u32, LoopMode, u32)>,

    // GPU timestamp queries (issue #3): [sim begin, sim end, render begin, render end]
    query_set: Option<wgpu::QuerySet>,
    resolve_buffer: Option<wgpu::Buffer>,
    staging_buffer: Option<wgpu::Buffer>,
    ts_pending: bool,
    ts_result: std::sync::Arc<std::sync::Mutex<Option<(f32, f32)>>>,
    pub gpu_times: Option<(f32, f32)>, // (sim ms, render ms)

    // renderer (built lazily for the first target format used)
    render_pipeline: Option<wgpu::RenderPipeline>,
    render_layout: Option<wgpu::BindGroupLayout>,
    render_uniform: wgpu::Buffer,
    /// Indexed by (scal<<1)|col (issue #25 tint slot; dummy-bound
    /// when colored smoke is off).
    render_bg: [Option<wgpu::BindGroup>; 4],
    render_format: Option<wgpu::TextureFormat>,
    blit_cache: HashMap<wgpu::TextureFormat, (wgpu::BindGroupLayout, wgpu::RenderPipeline)>,
    /// Cached blit bind group keyed by source (offscreen) size; invalidated
    /// whenever the offscreen texture is recreated.
    blit_bg: Option<((u32, u32), wgpu::BindGroup)>,
    /// Backplate blit pipeline cache (issue #19 phase 3), built lazily.
    blit_plate_cache: HashMap<wgpu::TextureFormat, (wgpu::BindGroupLayout, wgpu::RenderPipeline)>,
    /// Aspect uniform for the plate blit (created lazily, rewritten
    /// per encode).
    blit_plate_uniform: Option<wgpu::Buffer>,
    pub frame_index: u32,
}

impl Engine {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, adapter_info: wgpu::AdapterInfo) -> Self {
        // ---------- sim bind-group layout ----------
        let sim_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sim layout"),
            entries: &[
                uniform_entry(0),
                tex_entry(1, true),
                tex_entry(2, true),
                tex_entry(3, true),
                tex_entry(4, true),
                tex_entry(5, true),
                samp_entry(6),
                tex_entry(7, false),
                tex_entry(8, false),
                tex_entry(9, false),
                tex_entry(10, false),
                samp_entry(11),
            ],
        });
        let sim_uniform = make_buffer(
            &device,
            "sim uniform",
            std::mem::size_of::<SimUniform>() as u64,
        );

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sim pipeline layout"),
            bind_group_layouts: &[Some(&sim_layout)],
            immediate_size: 0,
        });
        let make_compute = |label: &str, pass: &str, entry: &str| -> wgpu::ComputePipeline {
            let code = sim_shader(pass);
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(Cow::Owned(code)),
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let pipe_forces = make_compute("forces", "forces", "main");
        let pipe_divergence = make_compute("divergence", "divergence", "main");
        let pipe_pressure = make_compute("pressure", "pressure", "main");
        let pipe_gradient = make_compute("gradient", "gradient", "main");
        let pipe_object_forces = make_compute("object forces", "object_forces", "main");
        let pipe_collider_vel = make_compute("collider vel", "collider_vel", "main");
        let pipe_collider_scal = make_compute("collider scal", "collider_scal", "main");
        let pipe_collider_subtract = make_compute("collider subtract", "collider_subtract", "main");
        let pipe_advect_vel = make_compute("advect vel", "advect", "advectVel");
        let pipe_advect_scal = make_compute("advect scalars", "advect", "advectScalars");
        let pipe_sources = make_compute("sources", "sources", "main");
        let pipe_clear = make_compute("clear", "clear", "main");

        // ---- seamless-loop crossfade pipeline (issue #11) ----
        let blend_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("loop blend layout"),
            entries: &[
                uniform_entry(0),
                tex_entry(1, true),
                tex_entry(2, true),
                tex_entry(3, true),
                tex_entry(4, true),
                tex_entry(5, false),
                tex_entry(6, false),
                // Colored-smoke tint (issue #25): bindings 7/8 sampled,
                // 9 storage. Dummy-bound when the feature is off.
                tex_entry(7, true),
                tex_entry(8, true),
                tex_entry(9, false),
            ],
        });
        let blend_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("loop blend"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/blend.wgsl"))),
        });
        let blend_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("loop blend pipeline layout"),
                bind_group_layouts: &[Some(&blend_layout)],
                immediate_size: 0,
            });
        let pipe_blend = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("loop blend"),
            layout: Some(&blend_pipeline_layout),
            module: &blend_module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let blend_uniform = make_buffer(
            &device,
            "loop blend uniform",
            std::mem::size_of::<BlendUniform>() as u64,
        );

        // ---- colored-smoke tint pipelines (issue #25) ----
        // Own layout (color.wgsl does not include sim_common) so the
        // stock sim bind groups/shaders stay bit-identical.
        let color_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("color layout"),
            entries: &[
                uniform_entry(0),
                tex_entry(1, true),
                tex_entry(2, true),
                tex_entry(3, true),
                samp_entry(4),
                tex_entry(5, false),
            ],
        });
        let color_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("colored smoke tint"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/color.wgsl"))),
        });
        let color_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("color pipeline layout"),
                bind_group_layouts: &[Some(&color_layout)],
                immediate_size: 0,
            });
        let make_color_pipe = |label: &str, entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&color_pipeline_layout),
                module: &color_module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let pipe_color_advect = make_color_pipe("advect color", "advectColor");
        let pipe_color_emit = make_color_pipe("emit color", "emitColor");
        let pipe_color_clear = make_color_pipe("clear color", "clearColor");
        let color_uniform = make_buffer(
            &device,
            "color uniform",
            std::mem::size_of::<ColorUniform>() as u64,
        );

        // ---- explosion pipelines (issue #35, own layout) ----
        let explosion_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("explosion layout"),
            entries: &[
                uniform_entry(0),
                tex_entry(1, true),
                tex_entry(2, true),
                tex_entry(3, false),
                tex_entry(4, false),
            ],
        });
        let explosion_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("explosions"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/explosion.wgsl"))),
        });
        let explosion_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("explosion pipeline layout"),
                bind_group_layouts: &[Some(&explosion_layout)],
                immediate_size: 0,
            });
        let make_explosion_pipe = |label: &str, entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&explosion_pipeline_layout),
                module: &explosion_module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let pipe_explosion_vel = make_explosion_pipe("explosion vel", "explosionVel");
        let pipe_explosion_scal = make_explosion_pipe("explosion scal", "explosionScal");
        let explosion_uniform = make_buffer(
            &device,
            "explosion uniform",
            std::mem::size_of::<ExplosionUniform>() as u64,
        );

        // ---- per-face boundary variant pipelines (issue #10) ----
        // One superset layout (like the sim layout); unused slots are
        // dummy-bound per entry. Dispatched only when any face is
        // non-Wall, leaving the stock pass set bit-identical.
        let bc_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("boundary layout"),
            entries: &[
                uniform_entry(0),
                tex_entry(1, true),
                tex_entry(2, true),
                tex_entry(3, true),
                tex_entry(4, true),
                samp_entry(5),
                tex_entry(6, false),
                tex_entry(7, false),
                tex_entry(8, false),
                tex_entry(9, false),
            ],
        });
        let bc_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("domain boundaries"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/boundary.wgsl"))),
        });
        let bc_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("boundary pipeline layout"),
            bind_group_layouts: &[Some(&bc_layout)],
            immediate_size: 0,
        });
        let make_bc_pipe = |label: &str, entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&bc_pipeline_layout),
                module: &bc_module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let pipe_bc_boundary_vel = make_bc_pipe("boundary vel", "boundaryVel");
        let pipe_bc_divergence = make_bc_pipe("boundary divergence", "divergenceBc");
        let pipe_bc_pressure = make_bc_pipe("boundary pressure", "pressureBc");
        let pipe_bc_gradient = make_bc_pipe("boundary gradient", "gradientBc");
        let pipe_bc_advect_vel = make_bc_pipe("boundary advect vel", "advectVelBc");
        let pipe_bc_advect_scal = make_bc_pipe("boundary advect scal", "advectScalarsBc");
        let pipe_bc_clear_pressure = make_bc_pipe("boundary clear pressure", "clearPressureBc");
        let bc_uniform = make_buffer(
            &device,
            "boundary uniform",
            std::mem::size_of::<BcUniform>() as u64,
        );

        // ---------- samplers ----------
        let clamp_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("clamp sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let repeat_samp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("repeat sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        // ---------- tileable noise texture (CPU generated) ----------
        let noise_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("noise 3d"),
            size: wgpu::Extent3d {
                width: NOISE_RES,
                height: NOISE_RES,
                depth_or_array_layers: NOISE_RES,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        upload_noise(&queue, &noise_tex, 0);
        let noise_view = noise_tex.create_view(&wgpu::TextureViewDescriptor::default());

        // ---------- placeholder field textures (replaced by alloc_grid) ----------
        let make_field = |label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: FIELD_FORMAT,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        // GPU timestamp queries (only when the device was created with the feature).
        let (query_set, resolve_buffer, staging_buffer) =
            if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
                let qs = device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("frame timestamps"),
                    count: 4,
                    ty: wgpu::QueryType::Timestamp,
                });
                let resolve = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("timestamp resolve"),
                    size: 32,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::QUERY_RESOLVE,
                    mapped_at_creation: false,
                });
                let staging = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("timestamp staging"),
                    size: 32,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                (Some(qs), Some(resolve), Some(staging))
            } else {
                (None, None, None)
            };

        let mut engine = Self {
            device: device.clone(),
            queue,
            adapter_info,
            sim_layout,
            sim_uniform,
            pipe_forces,
            pipe_divergence,
            pipe_pressure,
            pipe_gradient,
            pipe_object_forces,
            pipe_collider_vel,
            pipe_collider_scal,
            pipe_collider_subtract,
            pipe_advect_vel,
            pipe_advect_scal,
            pipe_sources,
            pipe_clear,
            pipe_blend,
            blend_layout,
            blend_uniform,
            blend_bg: Vec::new(),
            pipe_color_advect,
            pipe_color_emit,
            pipe_color_clear,
            color_layout,
            color_uniform,
            color_bg: Vec::new(),
            col: [None, None],
            cur_col: 0,
            color_live: false,
            pipe_explosion_vel,
            pipe_explosion_scal,
            explosion_layout,
            explosion_uniform,
            explosion_bg: Vec::new(),
            pipe_bc_boundary_vel,
            pipe_bc_divergence,
            pipe_bc_pressure,
            pipe_bc_gradient,
            pipe_bc_advect_vel,
            pipe_bc_advect_scal,
            pipe_bc_clear_pressure,
            bc_layout,
            bc_uniform,
            bc_bg: Vec::new(),
            bc_was_active: false,
            loop_vel: None,
            loop_scal: None,
            loop_press: None,
            loop_col: None,
            loop_snapshot_valid: false,
            loop_snapshot_time: 0.0,
            loop_snapshot_frame: 0,
            loop_cycle: 0,
            loop_cfg: None,
            sim_bg: Vec::new(),
            vel: [make_field("vel0"), make_field("vel1")],
            scal: [make_field("scal0"), make_field("scal1")],
            press: [make_field("press0"), make_field("press1")],
            div: make_field("div"),
            dummy_field: make_field("dummy"),
            noise_tex,
            noise_view,
            clamp_samp,
            repeat_samp,
            grid_res: 1,
            current_seed: 0,
            cur_vel: 0,
            cur_scal: 0,
            cur_press: 0,
            sim_time: 0.0,
            sim_frame: 0,
            query_set,
            resolve_buffer,
            staging_buffer,
            ts_pending: false,
            ts_result: std::sync::Arc::new(std::sync::Mutex::new(None)),
            gpu_times: None,
            render_pipeline: None,
            render_layout: None,
            render_uniform: make_buffer(
                &device,
                "render uniform",
                std::mem::size_of::<RenderUniform>() as u64,
            ),
            render_bg: [None, None, None, None],
            render_format: None,
            blit_cache: HashMap::new(),
            blit_bg: None,
            blit_plate_cache: HashMap::new(),
            blit_plate_uniform: None,
            frame_index: 0,
        };

        // ---------- renderer pipelines (created for both formats later) ----------
        // The render pipeline target format is parametrised; store a builder and
        // instantiate lazily via ensure_render_pipeline().
        engine.alloc_grid(64);
        engine
    }

    /// (Re)create the simulation field textures at `res`³ and clear them.
    pub fn alloc_grid(&mut self, res: u32) {
        let device = &self.device;
        let make_field = |label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: res,
                    height: res,
                    depth_or_array_layers: res,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: FIELD_FORMAT,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        self.vel = [make_field("velocity 0"), make_field("velocity 1")];
        self.scal = [make_field("scalars 0"), make_field("scalars 1")];
        self.press = [make_field("pressure 0"), make_field("pressure 1")];
        self.div = make_field("divergence");
        self.grid_res = res;
        // Grid size changed: any loop snapshot is meaningless.
        self.loop_vel = None;
        self.loop_scal = None;
        self.loop_press = None;
        self.loop_col = None;
        self.blend_bg.clear();
        self.loop_snapshot_valid = false;
        // Colored-smoke tint textures are grid-sized too (issue #25);
        // they re-allocate lazily on the next colored step/restore.
        self.col = [None, None];
        self.color_bg.clear();
        self.cur_col = 0;
        self.color_live = false;

        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let div_view = view(&self.div);
        let dummy_view = view(&self.dummy_field);
        let vel_views = [view(&self.vel[0]), view(&self.vel[1])];
        let scal_views = [view(&self.scal[0]), view(&self.scal[1])];
        let press_views = [view(&self.press[0]), view(&self.press[1])];

        // 16 bind groups: index ((v*2+s)*2+p)*2 + div_mode, where
        // div_mode 0 = divergence sampled for real (pressure iterations),
        // div_mode 1 = divergence storage-write for real (divergence/clear).
        self.sim_bg = (0..16)
            .map(|idx| {
                let div_storage = idx & 1;
                let p = (idx >> 1) & 1;
                let s = (idx >> 2) & 1;
                let v = (idx >> 3) & 1;
                let (div_sampled, div_stored) = if div_storage == 1 {
                    (&dummy_view, &div_view)
                } else {
                    (&div_view, &dummy_view)
                };
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("sim bind group"),
                    layout: &self.sim_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.sim_uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&vel_views[v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&scal_views[s]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&press_views[p]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(div_sampled),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&self.noise_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::Sampler(&self.clamp_samp),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(&vel_views[1 - v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: wgpu::BindingResource::TextureView(&scal_views[1 - s]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::TextureView(&press_views[1 - p]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: wgpu::BindingResource::TextureView(div_stored),
                        },
                        wgpu::BindGroupEntry {
                            binding: 11,
                            resource: wgpu::BindingResource::Sampler(&self.repeat_samp),
                        },
                    ],
                })
            })
            .collect();

        // Explosion bind groups (issue #35): 4 combos (vel<<1)|scal,
        // outputs are the other ping-pong slots.
        self.explosion_bg = (0..4)
            .map(|idx| {
                let v = (idx >> 1) & 1;
                let s = idx & 1;
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("explosion bind group"),
                    layout: &self.explosion_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.explosion_uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&vel_views[v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&scal_views[s]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&vel_views[1 - v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&scal_views[1 - s]),
                        },
                    ],
                })
            })
            .collect();

        // Boundary variant bind groups (issue #10): same 16-combo
        // indexing as sim_bg (div_mode selects sampled/stored div).
        self.bc_bg = (0..16)
            .map(|idx| {
                let div_storage = idx & 1;
                let p = (idx >> 1) & 1;
                let s = (idx >> 2) & 1;
                let v = (idx >> 3) & 1;
                let (div_sampled, div_stored) = if div_storage == 1 {
                    (&dummy_view, &div_view)
                } else {
                    (&div_view, &dummy_view)
                };
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("boundary bind group"),
                    layout: &self.bc_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.bc_uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&vel_views[v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&scal_views[s]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&press_views[p]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(div_sampled),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(&self.clamp_samp),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&vel_views[1 - v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(&scal_views[1 - s]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: wgpu::BindingResource::TextureView(&press_views[1 - p]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::TextureView(div_stored),
                        },
                    ],
                })
            })
            .collect();
        self.bc_was_active = false;

        // Renderer bind groups per scalar slot (layout ensured by caller format).
        self.rebuild_render_bg();
        self.reset();
    }

    fn rebuild_render_bg(&mut self) {
        // Called after field textures are recreated: refresh views if the
        // render pipeline has already been built for some format.
        if self.render_layout.is_some() {
            self.build_render_bgs();
        }
    }

    /// Whether the colored-smoke tint textures are allocated (issue #25).
    pub fn color_allocated(&self) -> bool {
        self.col[0].is_some()
    }

    /// Allocate the tint texture pair + bind groups (issue #25). Lazy:
    /// a run without colored smoke never pays the VRAM. Both slots are
    /// cleared to white (no tint), matching a fresh simulation.
    pub fn ensure_color_textures(&mut self) {
        if self.col[0].is_some() {
            return;
        }
        let res = self.grid_res;
        let make = |label: &str| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: res,
                    height: res,
                    depth_or_array_layers: res,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: FIELD_FORMAT,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        self.col = [Some(make("tint 0")), Some(make("tint 1"))];
        let view = |t: &Option<wgpu::Texture>| {
            t.as_ref()
                .expect("tint allocated")
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let vel_views = [
            self.vel[0].create_view(&wgpu::TextureViewDescriptor::default()),
            self.vel[1].create_view(&wgpu::TextureViewDescriptor::default()),
        ];
        let scal_views = [
            self.scal[0].create_view(&wgpu::TextureViewDescriptor::default()),
            self.scal[1].create_view(&wgpu::TextureViewDescriptor::default()),
        ];
        let col_views = [view(&self.col[0]), view(&self.col[1])];
        self.color_bg = (0..8)
            .map(|idx| {
                let v = (idx >> 2) & 1;
                let s = (idx >> 1) & 1;
                let c = idx & 1;
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("color bind group"),
                    layout: &self.color_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.color_uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&vel_views[v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&scal_views[s]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&col_views[c]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(&self.clamp_samp),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&col_views[1 - c]),
                        },
                    ],
                })
            })
            .collect();
        self.cur_col = 0;
        self.color_live = true;
        // Clear both slots to white (fresh fields = no tint).
        let (gx, gy, gz) = self.dispatch_groups();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("init color"),
            });
        for c in 0..2 {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("clear color"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipe_color_clear);
            pass.set_bind_group(0, &self.color_bg[c], &[]);
            pass.dispatch_workgroups(gx, gy, gz);
        }
        self.queue.submit([encoder.finish()]);
        // The render bind groups need the real tint views now.
        self.rebuild_render_bg();
    }

    fn color_bg(&self, vel: usize, scal: usize, col: usize) -> &wgpu::BindGroup {
        &self.color_bg[(vel << 2) | (scal << 1) | col]
    }

    /// Pack explosion rows for this substep (issue #35). Returns the
    /// uniform plus whether any blast is active (the dispatch gate);
    /// both come from the same `Params::explosion_state` evaluation
    /// at the substep midpoint, so packing and gating cannot diverge.
    fn pack_explosion_uniform(&self, params: &Params, dt: f32) -> (ExplosionUniform, bool) {
        let grid = self.grid_res;
        let mid = self.sim_time + 0.5 * dt;
        let mut rows = [[0.0; 4]; MAX_EXPLOSIONS * 4];
        let mut active = false;
        for i in 0..MAX_EXPLOSIONS {
            if let Some(st) = params.explosion_state(i, mid, dt) {
                active = true;
                let b = i * 4;
                rows[b] = [
                    st.position[0],
                    st.position[1],
                    st.position[2],
                    st.front_radius,
                ];
                rows[b + 1] = [
                    st.core_position[0],
                    st.core_position[1],
                    st.core_position[2],
                    st.core_radius,
                ];
                // Biot-Savart circulation step (issue #35 mushroom
                // pass): Gamma = 2*pi*sigma*v_peak, sigma matching
                // the shader's core radius for this ring size.
                let cell = params.domain() / grid as f32;
                let sigma = (1.8 * cell).max(0.22 * st.ring_radius);
                let gamma_step = st.dv_ring * 2.0 * std::f32::consts::PI * sigma;
                rows[b + 2] = [st.dv_shell, gamma_step, st.ring_radius, st.position[1]];
                rows[b + 3] = [st.fuel_step, st.smoke_step, st.temp_step, st.ring_step];
            }
        }
        (
            ExplosionUniform {
                grid_dt: [
                    dt,
                    self.sim_time,
                    params.domain() / grid as f32,
                    params.domain(),
                ],
                grid_dim: [grid, grid, grid, 0],
                rows,
            },
            active,
        )
    }

    fn pack_bc_uniform(&self, params: &Params, dt: f32) -> BcUniform {
        let grid = self.grid_res;
        let f = &params.domain_faces;
        BcUniform {
            grid_dt: [
                dt,
                self.sim_time,
                params.domain() / grid as f32,
                params.domain(),
            ],
            grid_dim: [grid, grid, grid, 0],
            faces: [f[0].code(), f[1].code(), f[2].code(), f[3].code()],
            faces2: [f[4].code(), f[5].code(), 0.0, 0.0],
            decay_burn: [
                params.smoke_dissipation,
                params.fuel_dissipation,
                params.temp_cooling,
                0.0,
            ],
            burn_row: [
                params.burn_rate,
                params.heat_release,
                params.smoke_yield,
                0.0,
            ],
        }
    }

    fn bc_bg(&self, vel: usize, scal: usize, press: usize, div_storage: bool) -> &wgpu::BindGroup {
        &self.bc_bg[((vel * 2 + scal) * 2 + press) * 2 + div_storage as usize]
    }

    fn pack_color_uniform(&self, params: &Params, dt: f32) -> ColorUniform {
        let grid = self.grid_res;
        let mut emitters = [[0.0; 4]; MAX_EMITTERS * 2];
        let mut colors = [[0.0; 4]; MAX_EMITTERS];
        for (i, e) in params.emitters.iter().take(MAX_EMITTERS).enumerate() {
            let b = i * 2;
            let (pos, _vel, _inherit) = match e.sample_path(self.sim_frame as f32, params.fps) {
                Some((pos, vel)) => (pos, vel, e.path_inherit_velocity),
                None => (e.position, [0.0; 3], 0.0),
            };
            emitters[b] = [pos[0], pos[1], pos[2], e.radius];
            // Smoke added this substep at full falloff (mirrors
            // sources.wgsl: smoke * rate * 2.2 * fall * dt).
            emitters[b + 1] = [
                e.smoke * e.rate * 2.2 * dt,
                if e.enabled { 1.0 } else { 0.0 },
                e.shape.code(),
                e.height,
            ];
            colors[i] = [e.smoke_color[0], e.smoke_color[1], e.smoke_color[2], 0.0];
        }
        ColorUniform {
            grid_dt: [
                dt,
                self.sim_time,
                params.domain() / grid as f32,
                params.domain(),
            ],
            grid_dim: [grid, grid, grid, 0],
            emitters,
            colors,
        }
    }

    fn ensure_render_pipeline(&mut self, format: wgpu::TextureFormat) {
        // If already built for this format, nothing to do.  We detect by
        // checking whether render_bg was built (non-placeholder) via a
        // stored format field on the pipeline — simpler: keep a static-ish
        // check using blit_cache-like sentinel is overkill; instead the
        // caller (app/headless) calls ensure_render_pipeline once per
        // format and we rebuild unconditionally when format changes.
        if self.render_format == Some(format) {
            return;
        }
        self.render_format = Some(format);
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("render layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            has_dynamic_offset: false,
                            min_binding_size: None,
                            ty: wgpu::BufferBindingType::Uniform,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: sampled_3d(),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: sampled_3d(),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // Colored-smoke tint (issue #25): sampled only when
                    // misc.w = 1; dummy-bound (1x1x1) otherwise.
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: sampled_3d(),
                        count: None,
                    },
                ],
            });
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("render pipeline layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("volume render"),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                    "shaders/render.wgsl"
                ))),
            });
        self.render_pipeline = Some(self.device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some("volume render"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                cache: None,
                multiview_mask: None,
            },
        ));
        self.render_layout = Some(layout);
        self.build_render_bgs();
    }

    fn build_render_bgs(&mut self) {
        let scal_views = [
            self.scal[0].create_view(&wgpu::TextureViewDescriptor::default()),
            self.scal[1].create_view(&wgpu::TextureViewDescriptor::default()),
        ];
        // Tint slot (issue #25): real texture when allocated, else the
        // 1x1x1 dummy (the shader only samples it when misc.w = 1).
        let dummy_view = self
            .dummy_field
            .create_view(&wgpu::TextureViewDescriptor::default());
        let col_views: [wgpu::TextureView; 2] = [
            match &self.col[0] {
                Some(t) => t.create_view(&wgpu::TextureViewDescriptor::default()),
                None => dummy_view.clone(),
            },
            match &self.col[1] {
                Some(t) => t.create_view(&wgpu::TextureViewDescriptor::default()),
                None => dummy_view,
            },
        ];
        let layout = self.render_layout.as_ref().expect("render layout");
        // Indexed by (scal<<1)|col.
        for idx in 0..4 {
            let s = (idx >> 1) & 1;
            let c = idx & 1;
            self.render_bg[idx] = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("render bind group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.render_uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&scal_views[s]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&self.noise_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.clamp_samp),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.repeat_samp),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&col_views[c]),
                    },
                ],
            }));
        }
    }

    /// Workgroup dispatch counts per axis. MUST match the
    /// `@workgroup_size` in src/shaders/*.wgsl (currently 16,4,4;
    /// swept on Apple M4 vs 4,4,4 / 8,4,4 / 8,8,4 / 32,4,2 — all within
    /// a few %; 16-wide x is the best measured and coalesces rows).
    fn dispatch_groups(&self) -> (u32, u32, u32) {
        let r = self.grid_res;
        (
            r.div_ceil(16).max(1),
            r.div_ceil(4).max(1),
            r.div_ceil(4).max(1),
        )
    }

    fn bg(&self, vel: usize, scal: usize, press: usize, div_storage: bool) -> &wgpu::BindGroup {
        &self.sim_bg[((vel * 2 + scal) * 2 + press) * 2 + div_storage as usize]
    }

    /// Zero all fields and restart time.
    pub fn reset(&mut self) {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("reset"),
            });
        let (gx, gy, gz) = self.dispatch_groups();
        // Two passes suffice: clear.wgsl writes every Out slot, so
        // (0,0,0) zeroes slot-1 fields and (1,1,1) zeroes slot-0 fields
        // (divOut is a single texture written by both). The previous
        // 8-combination loop rewrote each field four times.
        for i in 0..2 {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("clear fields"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipe_clear);
            pass.set_bind_group(0, self.bg(i, i, i, true), &[]);
            pass.dispatch_workgroups(gx, gy, gz);
        }
        // Colored-smoke tint (issue #25): white = no tint.
        if self.col[0].is_some() {
            for c in 0..2 {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("clear color"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_color_clear);
                pass.set_bind_group(0, &self.color_bg[c], &[]);
                pass.dispatch_workgroups(gx, gy, gz);
            }
        }
        self.queue.submit([encoder.finish()]);
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok();
        self.cur_vel = 0;
        self.cur_scal = 0;
        self.cur_press = 0;
        self.cur_col = 0;
        self.sim_time = 0.0;
        self.sim_frame = 0;
        // A reset clears the fields, so the saved seamless-loop state
        // no longer matches; re-arm on the next looped step.
        self.loop_snapshot_valid = false;
        self.loop_cycle = 0;
        self.loop_cfg = None;
        // Restart the render-jitter phase too (issue #13): frame_index
        // seeds the raymarch jitter hash, so without this a sim reset
        // (variation batch, loop restart) renders a different jitter
        // realization than a fresh run of the same state.
        self.frame_index = 0;
    }

    /// Regenerate the turbulence/detail noise for a new seed. Does not
    /// reset the sim (callers decide); no-op when the seed is unchanged.
    pub fn set_noise_seed(&mut self, seed: u32) {
        if seed == self.current_seed {
            return;
        }
        upload_noise(&self.queue, &self.noise_tex, seed);
        self.current_seed = seed;
    }

    /// (Re)create the loop snapshot textures + crossfade bind groups at
    /// the current grid resolution. Lazy: a run without seamless
    /// looping never pays the extra VRAM.
    fn ensure_loop_snapshot(&mut self) {
        if self.loop_vel.is_some() {
            // Fields exist; only the tint snapshot may still be
            // missing when colored smoke was enabled mid-run (#25).
            if self.col[0].is_some() && self.loop_col.is_none() {
                let res = self.grid_res;
                self.loop_col = Some(self.make_loop_field(res, "loop tint"));
                self.blend_bg.clear();
                self.build_blend_bgs();
            }
            return;
        }
        let res = self.grid_res;
        let make = |label: &str| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: res,
                    height: res,
                    depth_or_array_layers: res,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: FIELD_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        self.loop_vel = Some(make("loop velocity"));
        self.loop_scal = Some(make("loop scalars"));
        self.loop_press = Some(make("loop pressure"));
        if self.col[0].is_some() {
            self.loop_col = Some(make("loop tint"));
        }
        self.build_blend_bgs();
    }

    fn make_loop_field(&self, res: u32, label: &str) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: res,
                height: res,
                depth_or_array_layers: res,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: FIELD_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    /// Crossfade bind groups indexed (vel<<2)|(scal<<1)|col. Tint
    /// slots bind the 1x1x1 dummy when colored smoke/loop tint is
    /// absent (blend.wgsl writes there are discarded, loads unused).
    fn build_blend_bgs(&mut self) {
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let vel_views = [view(&self.vel[0]), view(&self.vel[1])];
        let scal_views = [view(&self.scal[0]), view(&self.scal[1])];
        let snap_vel = view(self.loop_vel.as_ref().expect("loop velocity"));
        let snap_scal = view(self.loop_scal.as_ref().expect("loop scalars"));
        let dummy = view(&self.dummy_field);
        let col_views: [wgpu::TextureView; 2] = [
            match &self.col[0] {
                Some(t) => view(t),
                None => dummy.clone(),
            },
            match &self.col[1] {
                Some(t) => view(t),
                None => dummy.clone(),
            },
        ];
        let snap_col = match &self.loop_col {
            Some(t) => view(t),
            None => dummy,
        };
        let layout = &self.blend_layout;
        self.blend_bg = (0..8)
            .map(|idx| {
                let c = idx & 1;
                let s = (idx >> 1) & 1;
                let v = (idx >> 2) & 1;
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("loop blend bind group"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.blend_uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&vel_views[v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&scal_views[s]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&snap_vel),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&snap_scal),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&vel_views[1 - v]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&scal_views[1 - s]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(&col_views[c]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: wgpu::BindingResource::TextureView(&snap_col),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::TextureView(&col_views[1 - c]),
                        },
                    ],
                })
            })
            .collect();
    }

    fn copy_field(
        encoder: &mut wgpu::CommandEncoder,
        src: &wgpu::Texture,
        dst: &wgpu::Texture,
        grid: u32,
    ) {
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: src,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: dst,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: grid,
                height: grid,
                depth_or_array_layers: grid,
            },
        );
    }

    /// Save the current velocity/scalar/pressure fields as the loop
    /// start state (issue #11). Called by `step_looped` before the
    /// first step of a seamless cycle (and again after a user reset).
    pub fn capture_loop_snapshot(&mut self) {
        self.ensure_loop_snapshot();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("loop snapshot"),
            });
        let grid = self.grid_res;
        Self::copy_field(
            &mut encoder,
            &self.vel[self.cur_vel],
            self.loop_vel.as_ref().expect("loop velocity"),
            grid,
        );
        Self::copy_field(
            &mut encoder,
            &self.scal[self.cur_scal],
            self.loop_scal.as_ref().expect("loop scalars"),
            grid,
        );
        Self::copy_field(
            &mut encoder,
            &self.press[self.cur_press],
            self.loop_press.as_ref().expect("loop pressure"),
            grid,
        );
        if let (Some(src), Some(dst)) = (&self.col[self.cur_col], &self.loop_col) {
            Self::copy_field(&mut encoder, src, dst, grid);
        }
        self.queue.submit([encoder.finish()]);
        self.loop_snapshot_valid = true;
        self.loop_snapshot_time = self.sim_time;
        self.loop_snapshot_frame = self.sim_frame;
    }

    /// Restore the saved loop start fields and clocks (issue #11).
    fn restore_loop_snapshot(&mut self) {
        if !self.loop_snapshot_valid {
            return;
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("loop restore"),
            });
        let grid = self.grid_res;
        Self::copy_field(
            &mut encoder,
            self.loop_vel.as_ref().expect("loop velocity"),
            &self.vel[self.cur_vel],
            grid,
        );
        Self::copy_field(
            &mut encoder,
            self.loop_scal.as_ref().expect("loop scalars"),
            &self.scal[self.cur_scal],
            grid,
        );
        Self::copy_field(
            &mut encoder,
            self.loop_press.as_ref().expect("loop pressure"),
            &self.press[self.cur_press],
            grid,
        );
        if let (Some(src), Some(dst)) = (&self.loop_col, &self.col[self.cur_col]) {
            Self::copy_field(&mut encoder, src, dst, grid);
        }
        self.queue.submit([encoder.finish()]);
        self.sim_time = self.loop_snapshot_time;
        self.sim_frame = self.loop_snapshot_frame;
        // Frame 0 of every loop uses the same jitter phase, so looped
        // exports reproduce the first cycle (issue #13 convention).
        self.frame_index = 0;
    }

    /// Crossfade the current fields towards the loop snapshot by `t`
    /// (0 = current, 1 = snapshot). Writes the other ping-pong slots
    /// and flips the current indices.
    fn blend_loop_snapshot(&mut self, t: f32) {
        self.ensure_loop_snapshot();
        let uniform = BlendUniform {
            grid: [self.grid_res, self.grid_res, self.grid_res, 0],
            misc: [t.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
        };
        write_uniform(&self.queue, &self.blend_uniform, &uniform);
        let (gx, gy, gz) = self.dispatch_groups();
        let col_idx = if self.color_allocated() {
            self.cur_col
        } else {
            0
        };
        let idx = (self.cur_vel << 2) | (self.cur_scal << 1) | col_idx;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("loop blend"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("loop blend"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipe_blend);
            pass.set_bind_group(0, &self.blend_bg[idx], &[]);
            pass.dispatch_workgroups(gx, gy, gz);
        }
        self.queue.submit([encoder.finish()]);
        self.cur_vel = 1 - self.cur_vel;
        self.cur_scal = 1 - self.cur_scal;
        if self.color_allocated() {
            self.cur_col = 1 - self.cur_col;
        }
    }

    /// Step one frame with the loop policy from `params` (issue #11).
    /// `Repeat` preserves the legacy hard reset; `Seamless` captures
    /// the pre-step state at cycle start, crossfades the final
    /// `loop_blend_frames` frames towards it, then restores it exactly.
    /// Callers should use this instead of `step` whenever loop
    /// playback/export is possible.
    pub fn step_looped(&mut self, params: &Params, frame_dt: f32) {
        if frame_dt <= 0.0 {
            return;
        }
        let lf = params.loop_frames;
        if lf == 0 {
            self.loop_cycle = 0;
            self.loop_cfg = None;
            self.step(params, frame_dt);
            return;
        }
        let cfg = (lf, params.loop_mode, params.loop_blend_frames);
        if self.loop_cfg != Some(cfg) {
            self.loop_cfg = Some(cfg);
            self.loop_cycle = 0;
            self.loop_snapshot_valid = false;
        }
        let seamless = params.loop_mode == LoopMode::Seamless;
        if seamless && !self.loop_snapshot_valid {
            self.capture_loop_snapshot();
        }
        self.step(params, frame_dt);
        self.loop_cycle = self.loop_cycle.wrapping_add(1);
        let len = lf as u64;
        if seamless && let Some(t) = loop_blend_t(self.loop_cycle, lf, params.loop_blend_frames) {
            self.blend_loop_snapshot(t);
        }
        if self.loop_cycle >= len {
            if seamless {
                self.restore_loop_snapshot();
                self.loop_cycle = 0;
            } else {
                self.reset();
            }
        }
    }

    fn pack_sim_uniform(&self, params: &Params, dt: f32) -> SimUniform {
        let grid = self.grid_res;
        let mut emitters = [[0.0; 4]; MAX_EMITTERS * 4];
        for (i, e) in params.emitters.iter().take(MAX_EMITTERS).enumerate() {
            let b = i * 4;
            // Issue #8: a non-empty path overrides the static position.
            // Sampling is frame-based so exports/tracks/paths share one
            // deterministic clock (sim_frame, not wall time).
            let (pos, path_vel, inherit) = match e.sample_path(self.sim_frame as f32, params.fps) {
                Some((pos, vel)) => (pos, vel, e.path_inherit_velocity),
                None => (e.position, [0.0; 3], 0.0),
            };
            emitters[b] = [pos[0], pos[1], pos[2], e.radius];
            emitters[b + 1] = [e.fuel, e.smoke, e.temp, e.rate];
            emitters[b + 2] = [
                e.swirl,
                if e.enabled { 1.0 } else { 0.0 },
                e.shape.code(),
                e.height,
            ];
            // Spare row (previously all zero): path velocity + inherit
            // factor. Zero for static emitters, so the stock shader
            // path is bit-identical.
            emitters[b + 3] = [path_vel[0], path_vel[1], path_vel[2], inherit];
        }
        let mut forces = [[0.0; 4]; MAX_FORCES * 3];
        for (i, f) in params.forces.iter().take(MAX_FORCES).enumerate() {
            let b = i * 3;
            forces[b] = [f.position[0], f.position[1], f.position[2], f.radius];
            forces[b + 1] = [
                f.strength,
                f.kind.code(),
                if f.enabled { 1.0 } else { 0.0 },
                f.axial_half_len,
            ];
            let ax = normalize3_f64(f.axis, [0.0, 1.0, 0.0]);
            forces[b + 2] = [ax[0], ax[1], ax[2], 0.0];
        }
        let mut colliders = [[0.0; 4]; MAX_COLLIDERS * 3];
        for (i, c) in params.colliders.iter().take(MAX_COLLIDERS).enumerate() {
            let b = i * 3;
            colliders[b] = [c.position[0], c.position[1], c.position[2], c.kind.code()];
            // Row +1: [sphere radius | box size.x, box size.y, box size.z, enabled]
            // (sphere/plane ignore the size slots; plane reads none of them).
            let row1_x = if c.kind == crate::params::ColliderKind::Box {
                c.size[0]
            } else {
                c.radius
            };
            colliders[b + 1] = [
                row1_x,
                c.size[1],
                c.size[2],
                if c.enabled { 1.0 } else { 0.0 },
            ];
            let n = normalize3_f64(c.normal, [0.0, 1.0, 0.0]);
            colliders[b + 2] = [n[0], n[1], n[2], c.friction];
        }
        SimUniform {
            // Per-preset domain edge (issue #32); params.domain() is
            // sanitized for GUI edits that bypass clamp(). Default
            // 8.0 reproduces the former constant exactly.
            grid_dt: [
                dt,
                self.sim_time,
                params.domain() / grid as f32,
                params.domain(),
            ],
            grid_dim: [grid, grid, grid, params.pressure_iters],
            buoy_drag: [
                params.buoyancy,
                params.drag,
                params.turbulence,
                params.turbulence_scale,
            ],
            turb_wind: [
                params.turbulence_speed,
                params.wind[0],
                params.wind[1],
                params.wind[2],
            ],
            decay: [
                params.smoke_dissipation,
                params.fuel_dissipation,
                params.temp_cooling,
                params.vorticity,
            ],
            burn: [
                params.burn_rate,
                params.heat_release,
                params.smoke_yield,
                0.0,
            ],
            emitters,
            forces,
            colliders,
            collider_flags: pack_collider_flags(params),
        }
    }

    /// Advance the simulation by `frame_dt` seconds (split into sub-steps).
    pub fn step(&mut self, params: &Params, frame_dt: f32) {
        let substeps = effective_substeps(frame_dt, params.substeps);
        let dt = frame_dt / substeps as f32;
        if dt <= 0.0 {
            return;
        }
        self.sim_frame = self.sim_frame.wrapping_add(1);
        // Colored-smoke tint textures allocate lazily on first use
        // (issue #25); a run that never enables the feature pays
        // nothing and dispatches nothing.
        if params.colored_smoke {
            self.ensure_color_textures();
            self.color_live = true;
        } else {
            // Stepping without the feature: any recorded tint goes
            // stale against the evolving scalars — stop rendering it.
            self.color_live = false;
        }
        let colored = params.colored_smoke && self.color_allocated();
        // Per-face boundaries (issue #10): variant pass set engages
        // only when any face is non-Wall. On a mode toggle the warm-
        // start pressure field is zeroed (its BCs changed).
        let bc_active = params.bc_active();
        let (gx, gy, gz) = self.dispatch_groups();
        if bc_active != self.bc_was_active {
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("bc pressure clear"),
                });
            for p in 0..2 {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("clear pressure bc"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_bc_clear_pressure);
                pass.set_bind_group(0, self.bc_bg(0, 0, p, false), &[]);
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.queue.submit([encoder.finish()]);
            self.bc_was_active = bc_active;
        }
        for sub in 0..substeps {
            let uniform = self.pack_sim_uniform(params, dt);
            write_uniform(&self.queue, &self.sim_uniform, &uniform);
            if colored {
                let cu = self.pack_color_uniform(params, dt);
                write_uniform(&self.queue, &self.color_uniform, &cu);
            }
            // Explosions (issue #35): packed per substep at its
            // midpoint; dispatched only while a blast is active.
            let explosion_active = if params.explosions.is_empty() {
                false
            } else {
                let (eu, active) = self.pack_explosion_uniform(params, dt);
                write_uniform(&self.queue, &self.explosion_uniform, &eu);
                active
            };
            if bc_active {
                let bu = self.pack_bc_uniform(params, dt);
                write_uniform(&self.queue, &self.bc_uniform, &bu);
            }

            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("sim step"),
                });

            // 1) forces: velocity (cur) -> other slot
            {
                let ts = if sub == 0 {
                    self.query_set
                        .as_ref()
                        .map(|qs| wgpu::ComputePassTimestampWrites {
                            query_set: qs,
                            beginning_of_pass_write_index: Some(0),
                            end_of_pass_write_index: None,
                        })
                } else {
                    None
                };
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("forces"),
                    timestamp_writes: ts,
                });
                pass.set_pipeline(&self.pipe_forces);
                pass.set_bind_group(
                    0,
                    self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_vel = 1 - self.cur_vel;

            // 1a) per-face boundary velocity restoration (issue #10):
            // undoes the legacy soft-wall damping for non-Wall faces
            // so the BC-aware projection/advection below govern.
            if bc_active {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("boundary vel"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_bc_boundary_vel);
                pass.set_bind_group(
                    0,
                    self.bc_bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
                self.cur_vel = 1 - self.cur_vel;
            }

            // 1b) collider velocity enforcement (issue #10; own pass
            // so stock shaders stay bit-identical — identity copy
            // when no collider is enabled)
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("collider vel"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_collider_vel);
                pass.set_bind_group(
                    0,
                    self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_vel = 1 - self.cur_vel;

            // 2) divergence of the new velocity (BC variant when any
            // face is non-Wall, issue #10)
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("divergence"),
                    timestamp_writes: None,
                });
                if bc_active {
                    pass.set_pipeline(&self.pipe_bc_divergence);
                    pass.set_bind_group(
                        0,
                        self.bc_bg(self.cur_vel, self.cur_scal, self.cur_press, true),
                        &[],
                    );
                } else {
                    pass.set_pipeline(&self.pipe_divergence);
                    pass.set_bind_group(
                        0,
                        self.bg(self.cur_vel, self.cur_scal, self.cur_press, true),
                        &[],
                    );
                }
                pass.dispatch_workgroups(gx, gy, gz);
            }

            // 3) pressure Jacobi iterations (warm-started; BC variant
            // carries Dirichlet ghosts at Open faces, issue #10)
            let mut p_in = self.cur_press;
            for _ in 0..params.pressure_iters {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("pressure"),
                    timestamp_writes: None,
                });
                if bc_active {
                    pass.set_pipeline(&self.pipe_bc_pressure);
                    pass.set_bind_group(
                        0,
                        self.bc_bg(self.cur_vel, self.cur_scal, p_in, false),
                        &[],
                    );
                } else {
                    pass.set_pipeline(&self.pipe_pressure);
                    pass.set_bind_group(0, self.bg(self.cur_vel, self.cur_scal, p_in, false), &[]);
                }
                pass.dispatch_workgroups(gx, gy, gz);
                p_in = 1 - p_in;
            }
            self.cur_press = p_in;

            // 4) gradient subtract: velocity -> other slot (BC variant
            // when active, issue #10)
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("gradient"),
                    timestamp_writes: None,
                });
                if bc_active {
                    pass.set_pipeline(&self.pipe_bc_gradient);
                    pass.set_bind_group(
                        0,
                        self.bc_bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                        &[],
                    );
                } else {
                    pass.set_pipeline(&self.pipe_gradient);
                    pass.set_bind_group(
                        0,
                        self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                        &[],
                    );
                }
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_vel = 1 - self.cur_vel;

            // 4b) force objects post-projection (issue #9): own pass so
            // the stock gradient/forces shaders stay bit-identical;
            // identity copy when no forces are configured.
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("object forces"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_object_forces);
                pass.set_bind_group(
                    0,
                    self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_vel = 1 - self.cur_vel;

            // 4c) explosion velocity impulse (issue #35): post-
            // projection (like object_forces) so the Jacobi solve
            // does not erase it; advected the same substep below.
            // Not dispatched at all while no blast is active.
            if explosion_active {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("explosion vel"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_explosion_vel);
                pass.set_bind_group(
                    0,
                    &self.explosion_bg[(self.cur_vel << 1) | self.cur_scal],
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
                self.cur_vel = 1 - self.cur_vel;
            }

            // 5) advect velocity by itself (BC variant folds the
            // backtrace at Reflect faces, issue #10)
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("advect vel"),
                    timestamp_writes: None,
                });
                if bc_active {
                    pass.set_pipeline(&self.pipe_bc_advect_vel);
                    pass.set_bind_group(
                        0,
                        self.bc_bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                        &[],
                    );
                } else {
                    pass.set_pipeline(&self.pipe_advect_vel);
                    pass.set_bind_group(
                        0,
                        self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                        &[],
                    );
                }
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_vel = 1 - self.cur_vel;

            // 5b) collider velocity re-enforcement after advection
            // (backtraced samples can pull velocity out of solids)
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("collider vel 2"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_collider_vel);
                pass.set_bind_group(
                    0,
                    self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_vel = 1 - self.cur_vel;

            // 6) advect scalars with the new velocity (velIn = cur_vel;
            // BC variant folds + sponges at Open faces, issue #10)
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("advect scalars"),
                    timestamp_writes: None,
                });
                if bc_active {
                    pass.set_pipeline(&self.pipe_bc_advect_scal);
                    pass.set_bind_group(
                        0,
                        self.bc_bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                        &[],
                    );
                } else {
                    pass.set_pipeline(&self.pipe_advect_scal);
                    pass.set_bind_group(
                        0,
                        self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                        &[],
                    );
                }
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_scal = 1 - self.cur_scal;

            // 6b) collider scalar kill (solids hold no smoke/fuel/temp)
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("collider scal"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_collider_scal);
                pass.set_bind_group(
                    0,
                    self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_scal = 1 - self.cur_scal;

            // 6c) explosion scalar dose (issue #35): after the
            // collider scalar kill (solids cannot be refilled) and
            // before sources (emitter fuel adds on top harmlessly).
            if explosion_active {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("explosion scal"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_explosion_scal);
                pass.set_bind_group(
                    0,
                    &self.explosion_bg[(self.cur_vel << 1) | self.cur_scal],
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
                self.cur_scal = 1 - self.cur_scal;
            }

            // 6c) colored-smoke tint advection (issue #25): backtrace
            // with the new velocity, like the scalars but no burn/decay.
            if colored {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("advect color"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_color_advect);
                pass.set_bind_group(
                    0,
                    self.color_bg(self.cur_vel, self.cur_scal, self.cur_col),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
                self.cur_col = 1 - self.cur_col;
            }

            // 7) emitters inject into scalars + velocity
            {
                let ts = if sub + 1 == substeps {
                    self.query_set
                        .as_ref()
                        .map(|qs| wgpu::ComputePassTimestampWrites {
                            query_set: qs,
                            beginning_of_pass_write_index: None,
                            end_of_pass_write_index: Some(1),
                        })
                } else {
                    None
                };
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("emitters"),
                    timestamp_writes: ts,
                });
                pass.set_pipeline(&self.pipe_sources);
                pass.set_bind_group(
                    0,
                    self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
            }
            self.cur_vel = 1 - self.cur_vel;
            self.cur_scal = 1 - self.cur_scal;

            // 7a) colored-smoke tint emission (issue #25): blend the
            // advected tint towards each emitter's tint by the share
            // of post-injection smoke it just added. Reads scalars,
            // writes only the tint — physics untouched.
            if colored {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("emit color"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_color_emit);
                pass.set_bind_group(
                    0,
                    self.color_bg(self.cur_vel, self.cur_scal, self.cur_col),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
                self.cur_col = 1 - self.cur_col;
            }

            // 7b) subtractive colliders (issue #33): after sources so
            // fresh injection reaching a flagged collider's contact
            // band is scrubbed the same substep. Own pass (stock
            // shaders stay bit-identical); not dispatched at all when
            // no enabled collider subtracts.
            if any_subtractive_collider(params) {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("collider subtract"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipe_collider_subtract);
                pass.set_bind_group(
                    0,
                    self.bg(self.cur_vel, self.cur_scal, self.cur_press, false),
                    &[],
                );
                pass.dispatch_workgroups(gx, gy, gz);
                self.cur_scal = 1 - self.cur_scal;
            }

            self.queue.submit([encoder.finish()]);
            self.sim_time += dt;
        }
    }

    /// Encode the raymarched volume into `target` (changed format handled by
    /// rebuilding the pipeline).  Returns no submit — caller submits.
    pub fn encode_volume(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        params: &Params,
        camera: &CameraRig,
        target: &wgpu::TextureView,
        size: (u32, u32),
        steps_override: Option<u32>,
    ) {
        self.encode_volume_inner(encoder, params, camera, target, size, steps_override, false);
    }

    /// Encode linear HDR (pre-tonemap) into an `Rgba16Float` target
    /// for EXR export (issue #17). Switches the render pipeline to
    /// the half-float format for this encode and restores the LDR
    /// pipeline afterwards, so callers can interleave freely.
    /// Returns no submit — caller submits.
    pub fn encode_volume_exr(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        params: &Params,
        camera: &CameraRig,
        target: &wgpu::TextureView,
        size: (u32, u32),
        steps_override: Option<u32>,
    ) {
        self.set_render_format(wgpu::TextureFormat::Rgba16Float);
        self.encode_volume_inner(encoder, params, camera, target, size, steps_override, true);
        self.set_render_format(wgpu::TextureFormat::Rgba8UnormSrgb);
    }

    #[allow(clippy::too_many_arguments)] // texture views/sizes are the API here
    fn encode_volume_inner(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        params: &Params,
        camera: &CameraRig,
        target: &wgpu::TextureView,
        size: (u32, u32),
        steps_override: Option<u32>,
        linear_hdr: bool,
    ) {
        let format = self
            .render_format
            .unwrap_or(wgpu::TextureFormat::Rgba8UnormSrgb);
        self.ensure_render_pipeline(format);

        let (fwd, right, up) = camera.basis();
        let eye = camera.eye();
        let (w, h) = size;
        let aspect = (w.max(1) as f32) / (h.max(1) as f32);
        let tan_half = (params.camera_fov_deg * 0.5).to_radians().tan();
        // GUI edits never pass through Params::clamp(), so re-check the
        // sun vector here: only a degenerate/zero vector falls back to
        // the default. Normalize on the host in f64 and let the shader
        // use the vector directly — runtime WGSL `normalize()` of the
        // raw vector differed from the old compile-time-folded literal
        // by ~1 ulp (one flipped pixel at 640x360); host f64 division
        // reproduces the folded result bit-for-bit.
        let sd = params.sun_direction;
        let sd_len2 = sd[0] * sd[0] + sd[1] * sd[1] + sd[2] * sd[2];
        let sun_raw = if sd_len2.is_finite() && sd_len2 > 1e-12 {
            sd
        } else {
            [-0.45, 0.75, -0.40]
        };
        let inv_len = 1.0
            / (sun_raw[0] as f64 * sun_raw[0] as f64
                + sun_raw[1] as f64 * sun_raw[1] as f64
                + sun_raw[2] as f64 * sun_raw[2] as f64)
                .sqrt();
        let sun_unit = [
            (sun_raw[0] as f64 * inv_len) as f32,
            (sun_raw[1] as f64 * inv_len) as f32,
            (sun_raw[2] as f64 * inv_len) as f32,
        ];
        let (point_rows, point_count) = pack_point_lights(params);
        let steps = steps_override.unwrap_or(params.raymarch_steps);
        let uniform = RenderUniform {
            cam_pos: [eye[0], eye[1], eye[2], tan_half],
            cam_fwd: [fwd[0], fwd[1], fwd[2], 1.0 / aspect],
            cam_right: [right[0], right[1], right[2], params.domain()],
            cam_up: [up[0], up[1], up[2], self.sim_time],
            viewport: [
                w as f32,
                h as f32,
                self.frame_index as f32,
                params.smoke_shadow,
            ],
            fire_a: [
                params.flame_intensity,
                params.flame_bias,
                params.flame_threshold,
                params.fire_palette as f32,
            ],
            fire_b: [
                params.smoke_density,
                params.smoke_flame_light,
                params.ambient_light,
                params.sun_light,
            ],
            smoke_col: [
                params.smoke_color[0],
                params.smoke_color[1],
                params.smoke_color[2],
                params.detail,
            ],
            detail_bg: [
                params.detail_scale,
                params.exposure,
                if params.show_floor { 1.0 } else { 0.0 },
                if params.show_bounds { 1.0 } else { 0.0 },
            ],
            bg_color: [
                params.background[0],
                params.background[1],
                params.background[2],
                steps as f32,
            ],
            misc: [
                if camera.ortho { 1.0 } else { 0.0 },
                camera.current.dist * tan_half,
                if params.transparent_background {
                    1.0
                } else {
                    0.0
                },
                // Colored-smoke tint active (issue #25): feature on, or
                // a tinted snapshot was restored and not stepped since
                // (`color_live`), so scrub/preview reproduces the
                // recorded look even with the toggle off.
                if self.color_allocated() && (params.colored_smoke || self.color_live) {
                    1.0
                } else {
                    0.0
                },
            ],
            custom0: [
                params.custom_fire_colors[0][0],
                params.custom_fire_colors[0][1],
                params.custom_fire_colors[0][2],
                0.0,
            ],
            custom1: [
                params.custom_fire_colors[1][0],
                params.custom_fire_colors[1][1],
                params.custom_fire_colors[1][2],
                0.0,
            ],
            custom2: [
                params.custom_fire_colors[2][0],
                params.custom_fire_colors[2][1],
                params.custom_fire_colors[2][2],
                0.0,
            ],
            custom3: [
                params.custom_fire_colors[3][0],
                params.custom_fire_colors[3][1],
                params.custom_fire_colors[3][2],
                0.0,
            ],
            custom4: [
                params.custom_fire_colors[4][0],
                params.custom_fire_colors[4][1],
                params.custom_fire_colors[4][2],
                0.0,
            ],
            sun_dir: [sun_unit[0], sun_unit[1], sun_unit[2], 0.0],
            point_meta: [point_count as f32, 0.0, 0.0, 0.0],
            point_lights: point_rows,
            // Issue #16/#17: pass id + pack mode + linear HDR flag
            // (z = 1 only on the Rgba16Float EXR path).
            pass_cfg: [
                params.render_pass_id() as f32,
                if params.pass_pack.is_empty() {
                    0.0
                } else {
                    1.0
                },
                if linear_hdr { 1.0 } else { 0.0 },
                0.0,
            ],
            pack_ch: [
                params
                    .pass_pack
                    .first()
                    .map(|c| crate::params::pass_channel_id_for(c) as f32)
                    .unwrap_or(0.0),
                params
                    .pass_pack
                    .get(1)
                    .map(|c| crate::params::pass_channel_id_for(c) as f32)
                    .unwrap_or(0.0),
                params
                    .pass_pack
                    .get(2)
                    .map(|c| crate::params::pass_channel_id_for(c) as f32)
                    .unwrap_or(0.0),
                params
                    .pass_pack
                    .get(3)
                    .map(|c| crate::params::pass_channel_id_for(c) as f32)
                    .unwrap_or(0.0),
            ],
        };
        write_uniform(&self.queue, &self.render_uniform, &uniform);
        self.frame_index = self.frame_index.wrapping_add(1);

        let ts = self
            .query_set
            .as_ref()
            .map(|qs| wgpu::RenderPassTimestampWrites {
                query_set: qs,
                beginning_of_pass_write_index: Some(2),
                end_of_pass_write_index: Some(3),
            });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("volume raymarch"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(
            self.render_pipeline
                .as_ref()
                .expect("render pipeline ensured"),
        );
        let tint_active = self.color_allocated() && (params.colored_smoke || self.color_live);
        let render_idx = (self.cur_scal << 1) | if tint_active { self.cur_col } else { 0 };
        pass.set_bind_group(
            0,
            self.render_bg[render_idx].as_ref().expect("render bg"),
            &[],
        );
        pass.draw(0..3, 0..1);
        self.render_format = Some(format);
    }

    /// Set the render target format (call before encode_volume when the
    /// destination format differs from the last one used).
    pub fn set_render_format(&mut self, format: wgpu::TextureFormat) {
        self.ensure_render_pipeline(format);
    }

    /// Blit `src` texture view into `dst` within `rect` (x, y, w, h) pixels.
    /// Drop the cached blit bind group (call when the offscreen source
    /// texture is recreated, even at the same size).
    pub fn invalidate_blit_cache(&mut self) {
        self.blit_bg = None;
    }

    #[allow(clippy::too_many_arguments)] // texture views/sizes are the API here
    pub fn encode_blit(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        src: &wgpu::TextureView,
        dst: &wgpu::TextureView,
        dst_format: wgpu::TextureFormat,
        dst_size: (u32, u32),
        src_size: (u32, u32),
        rect: (f32, f32, f32, f32),
    ) {
        let (layout, pipeline) = self.blit_cache.entry(dst_format).or_insert_with(|| {
            let layout = self
                .device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("blit layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                });
            let pl = self
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("blit pipeline layout"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                });
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("blit"),
                    source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                        "shaders/blit.wgsl"
                    ))),
                });
            let pipeline = self
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("blit"),
                    layout: Some(&pl),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: dst_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    cache: None,
                    multiview_mask: None,
                });
            (layout, pipeline)
        });
        // Cache the bind group per source size (created once per
        // offscreen texture; invalidated on recreation via
        // invalidate_blit_cache) instead of allocating one per frame.
        let bg = match &self.blit_bg {
            Some((size, bg)) if *size == src_size => bg.clone(),
            _ => {
                let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("blit bind group"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(src),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.clamp_samp),
                        },
                    ],
                });
                self.blit_bg = Some((src_size, bg.clone()));
                bg
            }
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("blit to surface"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let (dw, dh) = dst_size;
        pass.set_viewport(rect.0, rect.1, rect.2.max(1.0), rect.3.max(1.0), 0.0, 1.0);
        pass.set_scissor_rect(
            rect.0 as u32,
            rect.1 as u32,
            rect.2.max(1.0) as u32,
            rect.3.max(1.0) as u32,
        );
        let _ = (dw, dh);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Blit the (transparent) volume over a backplate texture into
    /// the viewport rect (issue #19 phase 3). `plate_aspect` is the
    /// plate's w/h; letterbox-contain is centred with edges clamped,
    /// matching the CPU composite used for exports in main.rs.
    #[allow(clippy::too_many_arguments)] // texture views/sizes are the API here
    pub fn encode_blit_plate(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        src: &wgpu::TextureView,
        plate: &wgpu::TextureView,
        plate_aspect: f32,
        dst: &wgpu::TextureView,
        dst_format: wgpu::TextureFormat,
        dst_size: (u32, u32),
        rect: (f32, f32, f32, f32),
    ) {
        let (layout, pipeline) = self.blit_plate_cache.entry(dst_format).or_insert_with(|| {
            let layout = self
                .device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("blit plate layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                has_dynamic_offset: false,
                                min_binding_size: None,
                                ty: wgpu::BufferBindingType::Uniform,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                });
            let pl = self
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("blit plate pipeline layout"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                });
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("blit plate"),
                    source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                        "shaders/blit_plate.wgsl"
                    ))),
                });
            let pipeline = self
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("blit plate"),
                    layout: Some(&pl),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: dst_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    cache: None,
                    multiview_mask: None,
                });
            (layout, pipeline)
        });
        if self.blit_plate_uniform.is_none() {
            self.blit_plate_uniform = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("blit plate uniform"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let target_aspect = rect.2.max(1.0) / rect.3.max(1.0);
        write_uniform(
            &self.queue,
            self.blit_plate_uniform.as_ref().expect("plate uniform"),
            &[plate_aspect, target_aspect, 0.0, 0.0],
        );
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit plate bind group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self
                        .blit_plate_uniform
                        .as_ref()
                        .expect("plate uniform")
                        .as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(src),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(plate),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.clamp_samp),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("blit plate to surface"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let _ = dst_size;
        pass.set_viewport(rect.0, rect.1, rect.2.max(1.0), rect.3.max(1.0), 0.0, 1.0);
        pass.set_scissor_rect(
            rect.0 as u32,
            rect.1 as u32,
            rect.2.max(1.0) as u32,
            rect.3.max(1.0) as u32,
        );
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Read back the current scalar/velocity fields and report maxima
    /// (smoke, fuel, temperature, |velocity|) plus the non-zero texel
    /// count of scalars.  Diagnostic used by the headless renderer logs.
    pub fn field_stats(&self, domain_size: f32) -> (f32, f32, f32, f32, usize, f32, f32, f32) {
        let s = self
            .readback_field(&self.scal[self.cur_scal], true, domain_size)
            .unwrap_or((0.0, 0.0, 0.0, 0.0, 0, 0.0, 0.0));
        let v = self
            .readback_field(&self.vel[self.cur_vel], false, domain_size)
            .unwrap_or((0.0, 0.0, 0.0, 0.0, 0, 0.0, 0.0));
        // vel branch: mz slot carries max upward velocity, mv carries |vel| max
        (s.0, s.1, s.2, v.3, s.4, s.5, s.6, v.2)
    }

    fn readback_field(
        &self,
        texture: &wgpu::Texture,
        is_scalars: bool,
        domain_size: f32,
    ) -> Option<(f32, f32, f32, f32, usize, f32, f32)> {
        let g = self.grid_res as usize;
        let raw_row = (g * 8) as u32;
        let bpr = align_up(raw_row, 256);
        let size = bpr as u64 * (g * g) as u64;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("field stats staging"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("field stats"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Default::default(),
                aspect: Default::default(),
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(g as u32),
                },
            },
            wgpu::Extent3d {
                width: g as u32,
                height: g as u32,
                depth_or_array_layers: g as u32,
            },
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        loop {
            self.device.poll(wgpu::PollType::Poll).ok();
            match rx.try_recv() {
                Ok(Ok(())) => break,
                Ok(Err(_)) => return None,
                Err(mpsc::TryRecvError::Empty) => {
                    self.device.poll(wgpu::PollType::wait_indefinitely()).ok();
                }
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        }
        let slice = buffer.slice(..);
        let mapped = slice.get_mapped_range().ok()?;
        let (mut mx, mut my, mut mz, mut mv) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut nonzero = 0usize;
        let mut sum_y = 0.0f32;
        let mut sum_s = 0.0f32;
        let mut top_y = 0.0f32;
        if is_scalars {
            for z in 0..g {
                for y in 0..g {
                    let row_start = (z * g + y) * bpr as usize;
                    for x in 0..g {
                        let o = row_start + x * 8;
                        let smoke = decode_f16(u16::from_le_bytes([mapped[o], mapped[o + 1]]));
                        let fuel = decode_f16(u16::from_le_bytes([mapped[o + 2], mapped[o + 3]]));
                        let temp = decode_f16(u16::from_le_bytes([mapped[o + 4], mapped[o + 5]]));
                        if smoke.abs() > 0.001 || fuel.abs() > 0.001 || temp.abs() > 0.001 {
                            nonzero += 1;
                        }
                        if smoke > 0.001 {
                            let wy = (y as f32 + 0.5) * (domain_size / g as f32);
                            sum_y += wy * smoke;
                            sum_s += smoke;
                            if smoke > 0.08 && wy > top_y {
                                top_y = wy;
                            }
                        }
                        mx = mx.max(smoke);
                        my = my.max(fuel);
                        mz = mz.max(temp);
                    }
                }
            }
        } else {
            for z in 0..g {
                for y in 0..g {
                    let row_start = (z * g + y) * bpr as usize;
                    for x in 0..g {
                        let o = row_start + x * 8;
                        let vx = decode_f16(u16::from_le_bytes([mapped[o], mapped[o + 1]]));
                        let vy = decode_f16(u16::from_le_bytes([mapped[o + 2], mapped[o + 3]]));
                        let vz = decode_f16(u16::from_le_bytes([mapped[o + 4], mapped[o + 5]]));
                        mv = mv.max((vx * vx + vy * vy + vz * vz).sqrt());
                        mz = mz.max(vy);
                    }
                }
            }
        }
        drop(mapped);
        buffer.unmap();
        let centroid_y = if sum_s > 0.0 { sum_y / sum_s } else { 0.0 };
        Some((mx, my, mz, mv, nonzero, centroid_y, top_y))
    }

    /// Copy one 3D field texture back and strip row padding: dense
    /// x-fastest list of 4 raw half-float bits per texel (issue #23).
    fn readback_field_halves(&self, texture: &wgpu::Texture) -> Option<Vec<u16>> {
        let g = self.grid_res as usize;
        let raw_row = (g * 8) as u32;
        let bpr = align_up(raw_row, 256);
        let size = bpr as u64 * (g * g) as u64;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("field halves readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("field halves readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Default::default(),
                aspect: Default::default(),
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(g as u32),
                },
            },
            wgpu::Extent3d {
                width: g as u32,
                height: g as u32,
                depth_or_array_layers: g as u32,
            },
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        loop {
            self.device.poll(wgpu::PollType::Poll).ok();
            match rx.try_recv() {
                Ok(Ok(())) => break,
                Ok(Err(_)) => return None,
                Err(mpsc::TryRecvError::Empty) => {
                    self.device.poll(wgpu::PollType::wait_indefinitely()).ok();
                }
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        }
        let slice = buffer.slice(..);
        let mapped = slice.get_mapped_range().ok()?;
        let mut out = Vec::with_capacity(g * g * g * 4);
        for z in 0..g {
            for y in 0..g {
                let row_start = (z * g + y) * bpr as usize;
                for x in 0..g {
                    let o = row_start + x * 8;
                    for c in 0..4 {
                        out.push(u16::from_le_bytes([
                            mapped[o + c * 2],
                            mapped[o + c * 2 + 1],
                        ]));
                    }
                }
            }
        }
        drop(mapped);
        buffer.unmap();
        Some(out)
    }

    /// Capture the full simulation state (velocity + scalars + pressure
    /// fields as raw half-float bits, plus clocks) for the snapshot cache
    /// (issue #23).  `frame_index` is the render-jitter phase stored with
    /// the snapshot; headless captures happen before the frame's render
    /// (`self.frame_index` is the value the render will use).
    pub fn capture_frame_snapshot(&self) -> Option<FrameSnapshot> {
        let g = self.grid_res;
        let vel = self.readback_field_halves(&self.vel[self.cur_vel])?;
        let scal = self.readback_field_halves(&self.scal[self.cur_scal])?;
        let press = self.readback_field_halves(&self.press[self.cur_press])?;
        let n = (g as usize).pow(3);
        let mut scalars = Vec::with_capacity(n * 3);
        for i in 0..n {
            scalars.push(scal[i * 4]);
            scalars.push(scal[i * 4 + 1]);
            scalars.push(scal[i * 4 + 2]);
        }
        let mut pressure = Vec::with_capacity(n);
        for i in 0..n {
            pressure.push(press[i * 4]);
        }
        // Colored-smoke tint (issue #25): empty when never allocated,
        // keeping colorless snapshots on the legacy v1 format.
        let color = match &self.col[self.cur_col] {
            Some(t) => self.readback_field_halves(t).unwrap_or_default(),
            None => Vec::new(),
        };
        Some(FrameSnapshot {
            grid_res: g,
            sim_frame: self.sim_frame,
            sim_time: self.sim_time,
            frame_index: self.frame_index,
            velocity: vel,
            scalars,
            pressure,
            color,
        })
    }

    /// Restore a captured snapshot into the live fields (issue #23):
    /// clears both ping-pong slots, uploads the raw half-float texels
    /// into slot 0, and restores the clocks/jitter phase. Loop state is
    /// reset (mid-cycle seamless snapshot state is not cached). Pressure
    /// is restored too, so stepping/resumed renders match an
    /// uninterrupted run bit-for-bit.
    pub fn restore_frame_snapshot(&mut self, snap: &FrameSnapshot) -> Result<(), String> {
        let g = self.grid_res as usize;
        if snap.grid_res as usize != g {
            return Err(format!(
                "snapshot grid {}³ does not match current grid {}³",
                snap.grid_res, self.grid_res
            ));
        }
        let n = g * g * g;
        if snap.velocity.len() != n * 4 || snap.scalars.len() != n * 3 || snap.pressure.len() != n {
            return Err(format!(
                "snapshot field lengths do not match grid {g}³ (vel {} scal {} press {})",
                snap.velocity.len(),
                snap.scalars.len(),
                snap.pressure.len()
            ));
        }
        if !snap.color.is_empty() && snap.color.len() != n * 4 {
            return Err(format!(
                "snapshot tint length {} does not match grid {g}³",
                snap.color.len()
            ));
        }
        if !snap.sim_time.is_finite() {
            return Err("snapshot sim_time is not finite".into());
        }
        // Clear both slots + bookkeeping (loop state, clocks, jitter).
        self.reset();
        let bpr = align_up((g * 8) as u32, 256) as usize;
        let mut vel_buf = vec![0u8; bpr * g * g];
        let mut scal_buf = vec![0u8; bpr * g * g];
        let mut press_buf = vec![0u8; bpr * g * g];
        let mut col_buf = vec![0u8; bpr * g * g];
        for z in 0..g {
            for y in 0..g {
                let dst_row = (z * g + y) * bpr;
                for x in 0..g {
                    let i = z * g * g + y * g + x;
                    let o = dst_row + x * 8;
                    for c in 0..4 {
                        let v = snap.velocity[i * 4 + c].to_le_bytes();
                        vel_buf[o + c * 2] = v[0];
                        vel_buf[o + c * 2 + 1] = v[1];
                    }
                    for c in 0..3 {
                        let v = snap.scalars[i * 3 + c].to_le_bytes();
                        scal_buf[o + c * 2] = v[0];
                        scal_buf[o + c * 2 + 1] = v[1];
                    }
                    let v = snap.pressure[i].to_le_bytes();
                    press_buf[o] = v[0];
                    press_buf[o + 1] = v[1];
                    if !snap.color.is_empty() {
                        for c in 0..4 {
                            let v = snap.color[i * 4 + c].to_le_bytes();
                            col_buf[o + c * 2] = v[0];
                            col_buf[o + c * 2 + 1] = v[1];
                        }
                    }
                }
            }
        }
        // Tinted snapshots force-allocate the tint field (issue #25)
        // before the upload closure borrows the queue.
        if !snap.color.is_empty() {
            self.ensure_color_textures();
        }
        let upload = |tex: &wgpu::Texture, data: &[u8]| {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: Default::default(),
                    aspect: Default::default(),
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr as u32),
                    rows_per_image: Some(g as u32),
                },
                wgpu::Extent3d {
                    width: g as u32,
                    height: g as u32,
                    depth_or_array_layers: g as u32,
                },
            );
        };
        upload(&self.vel[0], &vel_buf);
        upload(&self.scal[0], &scal_buf);
        upload(&self.press[0], &press_buf);
        // Tinted snapshots reproduce the recorded look regardless of
        // the current toggle (scrub/resume); colorless ones clear
        // any live tint.
        if snap.color.is_empty() {
            self.color_live = false;
        } else {
            upload(self.col[0].as_ref().expect("tint allocated"), &col_buf);
            self.cur_col = 0;
            self.color_live = true;
        }
        self.cur_vel = 0;
        self.cur_scal = 0;
        self.cur_press = 0;
        self.sim_frame = snap.sim_frame;
        self.sim_time = snap.sim_time;
        self.frame_index = snap.frame_index;
        Ok(())
    }

    /// Read back the current scalar fields (smoke, fuel, temperature),
    /// each a dense `grid_res³` array with index `x + nx*(y + ny*z)`.
    /// Used by the OpenVDB exporter.
    pub fn readback_scalars(&self) -> Option<(Vec<f32>, Vec<f32>, Vec<f32>)> {
        let g = self.grid_res as usize;
        let texture = &self.scal[self.cur_scal];
        let raw_row = (g * 8) as u32;
        let bpr = align_up(raw_row, 256);
        let size = bpr as u64 * (g * g) as u64;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scalars readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scalars readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Default::default(),
                aspect: Default::default(),
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(g as u32),
                },
            },
            wgpu::Extent3d {
                width: g as u32,
                height: g as u32,
                depth_or_array_layers: g as u32,
            },
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        loop {
            self.device.poll(wgpu::PollType::Poll).ok();
            match rx.try_recv() {
                Ok(Ok(())) => break,
                Ok(Err(_)) => return None,
                Err(mpsc::TryRecvError::Empty) => {
                    self.device.poll(wgpu::PollType::wait_indefinitely()).ok();
                }
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        }
        let slice = buffer.slice(..);
        let mapped = slice.get_mapped_range().ok()?;
        let mut smoke = Vec::with_capacity(g * g * g);
        let mut fuel = Vec::with_capacity(g * g * g);
        let mut temp = Vec::with_capacity(g * g * g);
        for z in 0..g {
            for y in 0..g {
                let row_start = (z * g + y) * bpr as usize;
                for x in 0..g {
                    let o = row_start + x * 8;
                    smoke.push(decode_f16(u16::from_le_bytes([mapped[o], mapped[o + 1]])));
                    fuel.push(decode_f16(u16::from_le_bytes([
                        mapped[o + 2],
                        mapped[o + 3],
                    ])));
                    temp.push(decode_f16(u16::from_le_bytes([
                        mapped[o + 4],
                        mapped[o + 5],
                    ])));
                }
            }
        }
        drop(mapped);
        buffer.unmap();
        Some((smoke, fuel, temp))
    }

    /// Read back the current velocity field (vx, vy, vz), each a dense
    /// `grid_res³` array with index `x + nx*(y + ny*z)` in sim
    /// coordinates (y-up). Used by the OpenVDB exporter (issue #20);
    /// axis swizzling for the file convention happens at the call site.
    pub fn readback_velocity(&self) -> Option<(Vec<f32>, Vec<f32>, Vec<f32>)> {
        let g = self.grid_res as usize;
        let texture = &self.vel[self.cur_vel];
        let raw_row = (g * 8) as u32;
        let bpr = align_up(raw_row, 256);
        let size = bpr as u64 * (g * g) as u64;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("velocity readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("velocity readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Default::default(),
                aspect: Default::default(),
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(g as u32),
                },
            },
            wgpu::Extent3d {
                width: g as u32,
                height: g as u32,
                depth_or_array_layers: g as u32,
            },
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        loop {
            self.device.poll(wgpu::PollType::Poll).ok();
            match rx.try_recv() {
                Ok(Ok(())) => break,
                Ok(Err(_)) => return None,
                Err(mpsc::TryRecvError::Empty) => {
                    self.device.poll(wgpu::PollType::wait_indefinitely()).ok();
                }
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        }
        let slice = buffer.slice(..);
        let mapped = slice.get_mapped_range().ok()?;
        let (mut vx, mut vy, mut vz) = (
            Vec::with_capacity(g * g * g),
            Vec::with_capacity(g * g * g),
            Vec::with_capacity(g * g * g),
        );
        for z in 0..g {
            for y in 0..g {
                let row_start = (z * g + y) * bpr as usize;
                for x in 0..g {
                    let o = row_start + x * 8;
                    vx.push(decode_f16(u16::from_le_bytes([mapped[o], mapped[o + 1]])));
                    vy.push(decode_f16(u16::from_le_bytes([
                        mapped[o + 2],
                        mapped[o + 3],
                    ])));
                    vz.push(decode_f16(u16::from_le_bytes([
                        mapped[o + 4],
                        mapped[o + 5],
                    ])));
                }
            }
        }
        drop(mapped);
        buffer.unmap();
        Some((vx, vy, vz))
    }

    /// Issue a resolve+copy of the frame timestamps (call after the
    /// frame's submits).  No-op if timestamps are unavailable or a
    /// previous resolve is still in flight.
    pub fn issue_timestamp_resolve(&mut self) {
        if self.ts_pending {
            return;
        }
        let (Some(qs), Some(resolve), Some(staging)) =
            (&self.query_set, &self.resolve_buffer, &self.staging_buffer)
        else {
            return;
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("timestamp resolve"),
            });
        encoder.resolve_query_set(qs, 0..4, resolve, 0);
        encoder.copy_buffer_to_buffer(resolve, 0, staging, 0, 32);
        self.queue.submit([encoder.finish()]);
        self.ts_pending = true;
        let staging_clone = staging.clone();
        let result = self.ts_result.clone();
        staging
            .slice(0..32)
            .map_async(wgpu::MapMode::Read, move |res| {
                if res.is_ok() {
                    let mut times = (0f32, 0f32);
                    let mut valid = (false, false);
                    {
                        let slice = staging_clone.slice(0..32);
                        if let Ok(view) = slice.get_mapped_range() {
                            let rd = |i: usize| -> u64 {
                                u64::from_le_bytes(view[i * 8..i * 8 + 8].try_into().unwrap())
                            };
                            let (t0, t1, t2, t3) = (rd(0), rd(1), rd(2), rd(3));
                            // (0,0) pairs mean the sample was lost (seen on
                            // macOS 26+ Metal) — treat them as missing rather
                            // than smoothing the readout toward 0ms.
                            if t0 != 0 && t1 > t0 {
                                times.0 = (t1 - t0) as f32 / 1e6;
                                valid.0 = true;
                            }
                            if t2 != 0 && t3 > t2 {
                                times.1 = (t3 - t2) as f32 / 1e6;
                                valid.1 = true;
                            }
                        }
                    }
                    staging_clone.unmap();
                    if (valid.0 || valid.1)
                        && let Ok(mut guard) = result.lock()
                    {
                        // Smooth a little so the readout doesn't jitter wildly.
                        *guard = Some(match *guard {
                            Some(prev) => (
                                if valid.0 {
                                    prev.0 * 0.7 + times.0 * 0.3
                                } else {
                                    prev.0
                                },
                                if valid.1 {
                                    prev.1 * 0.7 + times.1 * 0.3
                                } else {
                                    prev.1
                                },
                            ),
                            None => times,
                        });
                    }
                }
            });
    }

    /// Collect completed timestamp results (non-blocking poll).
    pub fn collect_timestamps(&mut self) {
        if !self.ts_pending {
            return;
        }
        self.device.poll(wgpu::PollType::Poll).ok();
        if let Ok(mut guard) = self.ts_result.try_lock()
            && let Some(times) = guard.take()
        {
            self.gpu_times = Some(times);
            self.ts_pending = false;
        }
    }

    /// Read back an RGBA8 texture into tightly packed RGBA bytes (blocking).
    pub fn readback_rgba(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Option<Vec<u8>> {
        let bytes_per_row = align_up(width * 4, 256);
        let size = bytes_per_row as u64 * height as u64;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback staging"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Default::default(),
                aspect: Default::default(),
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        let (tx, rx) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        // Wait without requiring pollster: poll the device until signalled.
        loop {
            self.device.poll(wgpu::PollType::Poll).ok();
            match rx.try_recv() {
                Ok(Ok(())) => break,
                Ok(Err(_)) => return None,
                Err(mpsc::TryRecvError::Empty) => {
                    self.device.poll(wgpu::PollType::wait_indefinitely()).ok();
                }
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        }
        let slice = buffer.slice(..);
        let mapped = slice.get_mapped_range().ok()?;
        let row = width as usize * 4;
        let mut out = Vec::with_capacity(row * height as usize);
        for y in 0..height as usize {
            let start = y * bytes_per_row as usize;
            out.extend_from_slice(&mapped[start..start + row]);
        }
        drop(mapped);
        buffer.unmap();
        Some(out)
    }

    /// Read back an `Rgba16Float` texture into raw half-float bits
    /// (R,G,B,A per pixel, row-major top-first) for EXR export
    /// (issue #17). Blocking, like `readback_rgba`.
    pub fn readback_rgba16f(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Option<Vec<u16>> {
        let bytes_per_row = align_up(width * 8, 256);
        let size = bytes_per_row as u64 * height as u64;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback16 staging"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("readback16"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Default::default(),
                aspect: Default::default(),
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        let (tx, rx) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        loop {
            self.device.poll(wgpu::PollType::Poll).ok();
            match rx.try_recv() {
                Ok(Ok(())) => break,
                Ok(Err(_)) => return None,
                Err(mpsc::TryRecvError::Empty) => {
                    self.device.poll(wgpu::PollType::wait_indefinitely()).ok();
                }
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        }
        let slice = buffer.slice(..);
        let mapped = slice.get_mapped_range().ok()?;
        let mut out = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height as usize {
            let start = y * bytes_per_row as usize;
            for x in 0..width as usize {
                let o = start + x * 8;
                for c in 0..4 {
                    out.push(u16::from_le_bytes([
                        mapped[o + c * 2],
                        mapped[o + c * 2 + 1],
                    ]));
                }
            }
        }
        drop(mapped);
        buffer.unmap();
        Some(out)
    }
}

fn align_up(v: u32, align: u32) -> u32 {
    v.div_ceil(align) * align
}

pub(crate) fn decode_f16(bits: u16) -> f32 {
    let sign = (bits >> 15) & 1;
    let exp = (bits >> 10) & 0x1f;
    let frac = (bits & 0x3ff) as f32;
    let mag = if exp == 0 {
        (frac / 1024.0) * 2f32.powi(-14)
    } else if exp == 31 {
        if frac == 0.0 { f32::INFINITY } else { f32::NAN }
    } else {
        (1.0 + frac / 1024.0) * 2f32.powi(exp as i32 - 15)
    };
    if sign == 1 { -mag } else { mag }
}

/// Encode an f32 as IEEE-754 binary16 (round-to-nearest-even), keeping
/// sign, inf and quiet-NaN. Used when importing f32 values into the
/// half-float GPU fields (issue #20 phase 2).
pub(crate) fn encode_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;
    if exp == 0xff {
        if mant == 0 {
            return sign | 0x7c00;
        }
        return sign | 0x7e00 | ((mant >> 13) as u16 & 0x03ff);
    }
    let unbiased = exp - 127;
    if unbiased > 15 {
        return sign | 0x7c00;
    }
    if unbiased < -24 {
        return sign;
    }
    if unbiased >= -14 {
        let mut m = mant >> 13;
        let rem = mant & 0x1fff;
        if rem > 0x1000 || (rem == 0x1000 && (m & 1) == 1) {
            m += 1;
            if m == 0x400 {
                let e = unbiased + 15 + 1;
                if e >= 31 {
                    return sign | 0x7c00;
                }
                return sign | ((e as u16) << 10);
            }
        }
        return sign | (((unbiased + 15) as u16) << 10) | m as u16;
    }
    // Subnormal: value = 2^(unbiased) * (1 + mant/2^23).
    let shift = (-unbiased - 14) as u32; // 1..=10
    let full = (1u32 << 23) | mant;
    let total_shift = shift + 13; // 14..=23
    let mut q = full >> total_shift;
    let rem = full & ((1u32 << total_shift) - 1);
    let half = 1u32 << (total_shift - 1);
    if rem > half || (rem == half && (q & 1) == 1) {
        q += 1;
    }
    if q >= 0x400 {
        return sign | 0x0400; // rounded up to the smallest normal
    }
    sign | q as u16
}

/// (Re)generate the noise texture contents for `seed` and upload them
/// in place; the texture/view/bind groups are untouched, so reseeding
/// never rebuilds pipelines or reallocates fields.
fn upload_noise(queue: &wgpu::Queue, tex: &wgpu::Texture, seed: u32) {
    let noise_data = generate_noise_texture(NOISE_RES, seed);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: Default::default(),
            aspect: Default::default(),
        },
        &noise_data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(NOISE_RES * 4),
            rows_per_image: Some(NOISE_RES),
        },
        wgpu::Extent3d {
            width: NOISE_RES,
            height: NOISE_RES,
            depth_or_array_layers: NOISE_RES,
        },
    );
}

/// murmur3 fmix64 finalizer: bijective avalanche mix, identity at 0
/// (so seed 0 reproduces the legacy noise texture exactly).
fn fmix64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 29;
    x = x.wrapping_mul(0x94D049BB133111EB);
    x ^= x >> 32;
    x
}

/// Tileable 3D value-noise texture: RGBA channels are independent noise
/// fields, each a sum of periodic octaves (periods 4/8/16/32 cells).
/// `seed` 0 yields the legacy texture (see `fmix64`).
fn generate_noise_texture(res: u32, seed: u32) -> Vec<u8> {
    let n = res as usize;
    let mut data = vec![0u8; n * n * n * 4];
    // Deterministic RNG (xorshift) so renders are reproducible. The
    // fmix64 mix keeps small seeds (1, 42, ...) from producing a
    // degenerate early lattice; the zero guard covers the one seed
    // whose mix would land on state 0 (xorshift fixed point).
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15 ^ fmix64(seed as u64);
    if state == 0 {
        state = 0x9E37_79B9_7F4A_7C15;
    }
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as u8
    };
    // Random lattice values per channel per octave, indexed [period][x][y][z][ch]
    let periods = [4usize, 8, 16, 32];
    let mut lattices: Vec<Vec<u8>> = Vec::new();
    for &p in &periods {
        let mut lat = vec![0u8; p * p * p * 4];
        for v in lat.iter_mut() {
            *v = next();
        }
        lattices.push(lat);
    }
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let mut acc = [0.0f32; 4];
                let amps = [0.10f32, 0.22, 0.45, 0.85];
                let mut norm = 0.0f32;
                for (oi, &p) in periods.iter().enumerate() {
                    let lat = &lattices[oi];
                    let at = |i: usize, j: usize, k: usize, ch: usize| -> f32 {
                        let i = i % p;
                        let j = j % p;
                        let k = k % p;
                        lat[(((k * p) + j) * p + i) * 4 + ch] as f32 / 255.0
                    };
                    let fx = x as f32 / n as f32 * p as f32;
                    let fy = y as f32 / n as f32 * p as f32;
                    let fz = z as f32 / n as f32 * p as f32;
                    let ix = fx.floor() as usize;
                    let iy = fy.floor() as usize;
                    let iz = fz.floor() as usize;
                    let tx = smooth(fx - ix as f32);
                    let ty = smooth(fy - iy as f32);
                    let tz = smooth(fz - iz as f32);
                    for (ch, acc_ch) in acc.iter_mut().enumerate() {
                        let c000 = at(ix, iy, iz, ch);
                        let c100 = at(ix + 1, iy, iz, ch);
                        let c010 = at(ix, iy + 1, iz, ch);
                        let c110 = at(ix + 1, iy + 1, iz, ch);
                        let c001 = at(ix, iy, iz + 1, ch);
                        let c101 = at(ix + 1, iy, iz + 1, ch);
                        let c011 = at(ix, iy + 1, iz + 1, ch);
                        let c111 = at(ix + 1, iy + 1, iz + 1, ch);
                        let x00 = c000 + (c100 - c000) * tx;
                        let x10 = c010 + (c110 - c010) * tx;
                        let x01 = c001 + (c101 - c001) * tx;
                        let x11 = c011 + (c111 - c011) * tx;
                        let y0 = x00 + (x10 - x00) * ty;
                        let y1 = x01 + (x11 - x01) * ty;
                        let v = y0 + (y1 - y0) * tz;
                        *acc_ch += v * amps[oi];
                    }
                    norm += amps[oi];
                }
                let idx = ((z * n + y) * n + x) * 4;
                for ch in 0..4 {
                    data[idx + ch] = (acc[ch] / norm * 255.0).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::RenderUniform;

    /// Seed 0 must reproduce the pre-seed (v0.4.3) texture exactly:
    /// first 32 bytes + full checksum captured from the original
    /// hard-coded-seed generator.
    #[test]
    fn noise_seed_zero_matches_legacy_golden() {
        let data = super::generate_noise_texture(16, 0);
        assert_eq!(
            &data[..32],
            &[
                124u8, 50, 182, 37, 53, 45, 171, 165, 80, 132, 119, 83, 134, 118, 157, 104, 107,
                89, 110, 143, 188, 153, 55, 173, 182, 114, 220, 163, 100, 116, 110, 96
            ]
        );
        let checksum: u64 = data
            .iter()
            .fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64));
        assert_eq!(checksum, 1676097004496365585);
    }

    #[test]
    fn noise_seeds_differ_and_are_nondegenerate() {
        let legacy = super::generate_noise_texture(16, 0);
        let one = super::generate_noise_texture(16, 1);
        let a42 = super::generate_noise_texture(16, 42);
        let b42 = super::generate_noise_texture(16, 42);
        assert_ne!(one, legacy);
        assert_ne!(a42, legacy);
        assert_ne!(one, a42);
        assert_eq!(a42, b42, "same seed must be deterministic");
        // Small seeds must not collapse to a near-constant lattice
        // (the raw-xorshift small-state trap fmix64 exists to avoid).
        let mut seen = [false; 256];
        for &v in &one {
            seen[v as usize] = true;
        }
        let distinct = seen.iter().filter(|&&s| s).count();
        assert!(distinct > 200, "seed 1 noise too degenerate: {distinct}");
    }

    #[test]
    fn effective_substeps_never_truncates_frame_dt() {
        // Default cadence keeps the requested count (bit-identical path).
        assert_eq!(super::effective_substeps(1.0 / 60.0, 2), 2);
        assert_eq!(super::effective_substeps(1.0 / 60.0, 1), 1);
        // Low fps raises the count instead of clamping dt to 0.05 s.
        assert_eq!(super::effective_substeps(1.0 / 12.0, 1), 2);
        assert_eq!(super::effective_substeps(1.0 / 12.0, 2), 2);
        assert_eq!(super::effective_substeps(0.2, 2), 4);
        // Degenerate inputs keep the requested count.
        assert_eq!(super::effective_substeps(0.0, 3), 3);
        assert_eq!(super::effective_substeps(-1.0, 0), 1);
    }

    #[test]
    fn f16_encode_decode_roundtrip_and_edges() {
        // Every representable half bit pattern (finite ones) must
        // decode -> encode back to the identical bit pattern: this is
        // what makes VDB f32 -> GPU f16 import exact for existing
        // half values.
        for bits in 0u16..=0xffff {
            let exp = (bits >> 10) & 0x1f;
            if exp == 31 {
                continue; // inf/nan handled separately
            }
            let v = super::decode_f16(bits);
            if v == 0.0 {
                // -0.0 must stay -0.0
                assert_eq!(super::encode_f16(v), bits & 0x8000, "zero {bits:#x}");
                continue;
            }
            assert_eq!(super::encode_f16(v), bits, "bits {bits:#x} value {v}");
        }
        // Rounding: 1.00048828125 (halfway between 1 and 1+2^-10)
        // rounds to even -> 1.0; slightly above rounds up.
        assert_eq!(super::encode_f16(1.0), 0x3c00);
        assert_eq!(super::encode_f16(1.0 + 2f32.powi(-11)), 0x3c00);
        assert_eq!(super::encode_f16(1.0 + 2f32.powi(-11) * 1.5), 0x3c01);
        // Overflow -> inf, NaN -> quiet NaN, negatives keep sign.
        assert_eq!(super::encode_f16(70000.0), 0x7c00);
        assert_eq!(super::encode_f16(-70000.0), 0xfc00);
        assert!(super::encode_f16(f32::NAN) & 0x7c00 == 0x7c00);
        assert_eq!(super::encode_f16(-2.0), 0xc000);
        // Subnormals.
        assert_eq!(super::encode_f16(2f32.powi(-24)), 0x0001);
        assert_eq!(super::encode_f16(-2f32.powi(-15)), 0x8200);
    }

    /// The WGSL `SimU` struct must mirror this layout; `forces` was
    /// appended trailing (issue #9) so v0.5.0 offsets stay put,
    /// `collider_flags` likewise trailing (issue #33).
    #[test]
    fn sim_uniform_layout_matches_wgsl() {
        assert_eq!(std::mem::size_of::<super::SimUniform>(), 992);
        assert_eq!(std::mem::offset_of!(super::SimUniform, emitters), 96);
        assert_eq!(std::mem::offset_of!(super::SimUniform, forces), 352);
        assert_eq!(std::mem::offset_of!(super::SimUniform, colliders), 736);
        assert_eq!(std::mem::offset_of!(super::SimUniform, collider_flags), 928);
    }

    /// BcU (boundary.wgsl): 6 vec4 rows = 96 B; faces at offset 32.
    #[test]
    fn bc_uniform_layout_matches_wgsl() {
        assert_eq!(std::mem::size_of::<super::BcUniform>(), 96);
        assert_eq!(std::mem::offset_of!(super::BcUniform, faces), 32);
        assert_eq!(std::mem::offset_of!(super::BcUniform, decay_burn), 64);
    }

    #[test]
    fn pack_collider_flags_and_gate() {
        use crate::params::Collider;
        let mut p = crate::params::Params::default();
        assert!(
            super::pack_collider_flags(&p)
                .iter()
                .all(|r| r == &[0.0; 4])
        );
        assert!(!super::any_subtractive_collider(&p));

        let a = Collider {
            subtract_smoke: true,
            ..Default::default()
        };
        let b = Collider {
            subtract_flame: true,
            enabled: false,
            ..Default::default()
        }; // packed as-is; the gate ignores disabled
        p.colliders = vec![a, b];
        let rows = super::pack_collider_flags(&p);
        assert_eq!(rows[0], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(rows[1], [0.0, 1.0, 0.0, 0.0]);
        assert!(
            super::any_subtractive_collider(&p),
            "enabled smoke flag gates on"
        );

        p.colliders[0].enabled = false;
        assert!(
            !super::any_subtractive_collider(&p),
            "disabled-only flags never dispatch"
        );
    }

    /// The WGSL `RenderU` struct must mirror this layout field-for-field;
    /// `sun_dir` then point lights were appended trailing (issue #15)
    /// so existing offsets stay.
    #[test]
    fn render_uniform_layout_matches_wgsl() {
        assert_eq!(std::mem::size_of::<RenderUniform>(), 448);
        assert_eq!(std::mem::offset_of!(RenderUniform, sun_dir), 256);
        assert_eq!(std::mem::offset_of!(RenderUniform, misc), 160);
        assert_eq!(std::mem::offset_of!(RenderUniform, point_meta), 272);
        assert_eq!(std::mem::offset_of!(RenderUniform, point_lights), 288);
        // Trailing append (issue #16): pass_cfg then pack_ch.
        assert_eq!(std::mem::offset_of!(RenderUniform, pass_cfg), 416);
        assert_eq!(std::mem::offset_of!(RenderUniform, pack_ch), 432);
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)] // test pokes fields on defaults
    fn pack_point_lights_compacts_and_sanitizes() {
        use crate::params::PointLight;
        let mut p = crate::params::Params::default();
        let (rows, n) = super::pack_point_lights(&p);
        assert_eq!(n, 0);
        assert!(rows.iter().all(|r| r.iter().all(|v| *v == 0.0)));

        let good = PointLight::new([1.0, 2.0, 3.0], [1.0, 0.5, 0.25], 3.0, 9.0);
        let mut off = PointLight::default();
        off.enabled = false;
        let mut bad_range = PointLight::default();
        bad_range.range = 0.0;
        let mut nan_light = PointLight::default();
        nan_light.intensity = f32::NAN;
        p.point_lights = vec![off, good.clone(), bad_range, nan_light];
        let (rows, n) = super::pack_point_lights(&p);
        assert_eq!(
            n, 1,
            "disabled/non-finite/bad-range skipped, order compacted"
        );
        assert_eq!(rows[0], [1.0, 2.0, 3.0, 3.0]);
        assert_eq!(rows[1], [1.0, 0.5, 0.25, 9.0]);

        // Truncation at MAX_POINT_LIGHTS.
        p.point_lights = (0..10).map(|_| good.clone()).collect();
        let (_, n) = super::pack_point_lights(&p);
        assert_eq!(n, 4);
    }

    #[test]
    fn loop_blend_schedule_ramps_to_the_seam() {
        // len 10, blend 4 -> cycles 7,8,9 are 0.25/0.5/0.75; cycle 10
        // is the restore path (None here).
        assert_eq!(super::loop_blend_t(0, 10, 4), None);
        assert_eq!(super::loop_blend_t(6, 10, 4), None);
        assert_eq!(super::loop_blend_t(7, 10, 4), Some(0.25));
        assert_eq!(super::loop_blend_t(8, 10, 4), Some(0.5));
        assert_eq!(super::loop_blend_t(9, 10, 4), Some(0.75));
        assert_eq!(super::loop_blend_t(10, 10, 4), None);
        // Blend longer than the loop clamps to len-1; blend 0 disables.
        assert_eq!(super::loop_blend_t(2, 3, 99), Some(0.5));
        assert_eq!(super::loop_blend_t(1, 3, 0), None);
        assert_eq!(super::loop_blend_t(1, 1, 1), None);
    }

    #[test]
    fn emitter_spare_row_carries_path_velocity() {
        // The static path packs the spare row as zero, so existing
        // presets keep the stock shader output.
        let mut p = crate::params::Params::default();
        let engine_pack = |p: &crate::params::Params| {
            // Mirror the packing expression without a GPU engine.
            let e = &p.emitters[0];
            match e.sample_path(5.0, 60.0) {
                Some((_, vel)) => [vel[0], vel[1], vel[2], e.path_inherit_velocity],
                None => [0.0; 4],
            }
        };
        assert_eq!(engine_pack(&p), [0.0; 4]);
        p.emitters[0].path = vec![
            crate::params::PathKey {
                frame: 0,
                position: [1.0, 0.0, 1.0],
            },
            crate::params::PathKey {
                frame: 10,
                position: [3.0, 0.0, 1.0],
            },
        ];
        let row = engine_pack(&p);
        assert!(row[0] > 0.0 && row[1] == 0.0 && row[2] == 0.0);
        assert!((row[3] - 1.0).abs() < 1e-6);
    }
}
