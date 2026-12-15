//! Spectrum — real-time GPU volumetric flames & smoke.
//!
//! Two modes:
//!   * windowed (default): interactive egui app with live GPU simulation
//!   * headless (`--headless`): renders a PNG sequence off-screen (ideal
//!     for scripted renders and CI smoke tests)
//!
//! See `--help`.

mod cache;
mod camera;
mod engine;
mod exr;
mod params;
mod ui;
mod vdb;

use camera::CameraRig;
use engine::Engine;
use params::{Params, Preset};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use winit::application::ApplicationHandler;
use winit::dpi::Size;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::ModifiersState;
use winit::window::{Window, WindowId};

// ---------------------------------------------------------------- CLI ----

#[derive(Clone, Debug)]
struct Cli {
    headless: bool,
    preset: Option<String>,
    frames: u32,
    warmup: u32,
    /// Whether `--warmup` was passed explicitly (issue #23): resume
    /// modes (`--import-vdb`/`--cache-resume`) default warmup to 0
    /// unless the user asked for steps.
    warmup_explicit: bool,
    width: u32,
    height: u32,
    out: PathBuf,
    snapshot: Option<PathBuf>,
    azimuth_deg: Option<f32>,
    elevation_deg: Option<f32>,
    distance: Option<f32>,
    camera: Option<PathBuf>,
    steps: Option<u32>,
    grid: Option<u32>,
    time_scale: Option<f32>,
    fov_deg: Option<f32>,
    seed: Option<u32>,
    dump_preset: Option<String>,
    dump_out: Option<PathBuf>,
    dump_thumbs: Option<PathBuf>,
    flipbook: bool,
    flip_cols: Option<u32>,
    fps: Option<f32>,
    loop_frames: Option<u32>,
    loop_mode: Option<params::LoopMode>,
    loop_blend: Option<u32>,
    keyframes: Vec<String>,
    path_keys: Vec<String>,
    emitter_colors: Vec<String>,
    out_format: Option<ui::ExportFormat>,
    sets: Vec<String>,
    transparent: bool,
    vdb_out: Option<PathBuf>,
    vdb_axis: Option<String>,
    vdb_velocity: bool,
    vdb_unit_scale: Option<f32>,
    vdb_threshold: Option<f32>,
    import_vdb: Option<PathBuf>,
    import_frame: u32,
    cache_out: Option<PathBuf>,
    cache_in: Option<PathBuf>,
    cache_frame: Option<u32>,
    cache_range: Option<(u32, u32)>,
    cache_resume: Option<u32>,
    cache_max_mb: Option<f32>,
    pass: Option<String>,
    pack: Option<Vec<String>>,
    backplate: Option<PathBuf>,
    varies: Vec<String>,
    variations: u32,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            headless: false,
            preset: None,
            frames: 60,
            warmup: 120,
            warmup_explicit: false,
            width: 1280,
            height: 720,
            out: PathBuf::from("exports/sequence"),
            snapshot: None,
            azimuth_deg: None,
            elevation_deg: None,
            distance: None,
            camera: None,
            steps: None,
            grid: None,
            time_scale: None,
            fov_deg: None,
            seed: None,
            dump_preset: None,
            dump_out: None,
            dump_thumbs: None,
            flipbook: false,
            flip_cols: None,
            fps: None,
            loop_frames: None,
            loop_mode: None,
            loop_blend: None,
            keyframes: Vec::new(),
            path_keys: Vec::new(),
            emitter_colors: Vec::new(),
            out_format: None,
            sets: Vec::new(),
            transparent: false,
            vdb_out: None,
            vdb_axis: None,
            vdb_velocity: false,
            vdb_unit_scale: None,
            vdb_threshold: None,
            import_vdb: None,
            import_frame: 0,
            cache_out: None,
            cache_in: None,
            cache_frame: None,
            cache_range: None,
            cache_resume: None,
            cache_max_mb: None,
            pass: None,
            pack: None,
            backplate: None,
            varies: Vec::new(),
            variations: 1,
        }
    }
}

const HELP: &str = "\
Spectrum — real-time GPU volumetrics (flames & smoke)

USAGE:
  spectrum [OPTIONS]

  (no options)                     Launch the interactive windowed app.
  --headless                       Render off-screen instead of opening a window.

OPTIONS:
  --headless                       Headless mode (required for --frames/--snapshot)
  --preset <NAME|FILE.json>        Built-in preset name (Campfire, Bunsen Burner,
                                   Torch, Bonfire, Chimney Smoke, Volcano Vent,
                                   Gas Flare, Twin Jets) or a preset JSON file
  --frames <N>                     PNG sequence length (default 60)
  --warmup <N>                     Sim steps before first capture (default 120;
                                   each step advances 1/fps × time-scale s)
  --width <N> --height <N>         Render size (default 1280x720)
  --out <DIR>                      Sequence output directory (default exports/sequence)
  --snapshot <FILE.png>            Save a single PNG after warmup
  --azimuth <DEG>                  Camera azimuth (default 40.1)
  --elevation <DEG>                Camera elevation (default 18.3)
  --distance <F>                   Camera distance (default 11.04)
  --fov <DEG>                      Camera vertical FOV in degrees (default:
                                   preset value, else 50)
  --camera <FILE.json>             Camera pose JSON (target/azimuth/
                                   elevation/distance/eye/fov_deg/ortho);
                                   explicit --azimuth/--elevation/--distance
                                   and --fov win over the file (headless)
  --steps <N>                      Raymarch steps override
  --grid <N>                       Simulation grid resolution (48/64/96/128)
  --time-scale <F>                 Simulation time scale
  --seed <N>                       Noise seed (default: preset value, else
                                   0 = legacy default texture)
  --dump-preset <NAME|all>         Write a preset as JSON and exit ('all'
                                   materializes every built-in preset)
  --dump-out <FILE|DIR>            Output file (or directory for 'all')
  --dump-thumbs <DIR>              Render a 320x180 thumbnail per built-in
                                   preset into DIR (and write the pack
                                   index.json next to DIR), then exit
  --flipbook                       Also pack the sequence into flipbook.png
                                   (+ flipbook.json metadata) in --out dir
  --flip-cols <N>                  Flipbook columns (default: ceil(sqrt(frames)))
  --fps <N>                        Scene FPS: deterministic step cadence +
                                   flipbook metadata (default: preset fps, else 60)
  --loop-frames <N>                Loop length in frames (0 = off, default:
                                   preset value)
  --loop-mode <MODE>               repeat (hard restart, default) or seamless
                                   (crossfade into the saved loop start)
  --loop-blend <N>                 Seamless mode: crossfade frames (default 12)
  --keyframe <FIELD@FRAME=VALUE>   Add a keyframe (repeatable), e.g.
                                   --keyframe flame_intensity@0=1 \
                                   --keyframe wind.x@0=0 --keyframe wind.x@60=3.
                                   Fields: globals (flame_intensity,
                                   buoyancy, wind.x, ...) and emitterN
                                   rate/fuel/smoke/temp/swirl/radius/height.
                                   Structural/UI-only settings (grid/domain/seed/
                                   fps/loop, render resolution/quality) are
                                   intentionally not animatable.
  --path-key <E@FRAME=X,Y,Z>       Add an emitter path key (repeatable), e.g.
                                   --path-key 0@0=4,0.2,4 --path-key 0@30=2,0.2,6
  --emitter-color <E=R,G,B>        Set an emitter's colored-smoke tint
                                   (repeatable; implies --set
                                   colored_smoke=true), e.g.
                                   --emitter-color 0=1,0.2,0.15
  --format <FMT>                   png (default), jpg, webp (lossless),
                                   gif (256-colour still), tga or exr
                                   (linear HDR half float, pre-tonemap);
                                   snapshot extension switches to match;
                                   flipbook sheet is PNG, or EXR when
                                   --format exr (headless only)
  --set <KEY=VALUE>                Override a parameter (repeatable, headless).
                                   KEY is a snake_case Params field, e.g.
                                   --set buoyancy=0 --set smoke_density=3
                                   --set fire_palette=2 --set wind=[1,0,0]
  --transparent                    Render with transparent background
                                   (alpha = flame/smoke coverage, no floor)
  --vdb-out <PATH>                 Export OpenVDB volumetrics (.vdb with
                                   density/fuel/temperature grids).  A .vdb
                                   path writes one file (single frame); a
                                   directory writes frame_%04d.vdb per frame
  --vdb-axis <AXIS>                VDB axis preset: blender_zup (default)
                                   or yup (Houdini/Maya Y-up)
  --vdb-velocity                   Also export velocity_x/y/z grids
  --vdb-unit-scale <F>             VDB length-unit scale (1 = metres,
                                   0.01 = centimetres; default 1)
  --vdb-threshold <F>              VDB near-empty threshold 0..1 (values
                                   below are written as 0; default 0)
  --import-vdb <FILE.vdb>          Import a Spectrum-written VDB into the
                                   sim fields before warmup (smoke/fuel/
                                   temperature + velocity_x/y/z if present;
                                   warmup defaults to 0 here)
  --import-frame <N>               Timeline frame recorded with the imported
                                   VDB (default 0; sim_time = N * frame_dt)
  --cache-out <DIR>                Record per-frame field snapshots while
                                   rendering/exporting (manifest.json +
                                   frame_%04d.spcsnap per output frame)
  --cache-in <DIR>                 Read snapshots from a cache directory
  --cache-frame <N>                With --cache-in: render cached frame N
                                   only (no simulation; scrub)
  --cache-range <A-B>              With --cache-in: render cached frames A..B
                                   inclusive into --out (no simulation)
  --cache-resume <N>               With --cache-in: restore cached frame N
                                   and continue stepping from it
                                   (warmup defaults to 0 in resume modes
                                   unless --warmup is given)
  --cache-max-mb <F>               Disk cap for --cache-out recordings (MiB;
                                   default 512; recording stops at the cap)
  --pass <NAME>                    Render pass: beauty (default), depth,
                                   smoke_mask, flame_mask, emissive or
                                   temperature (scalar passes are raw
                                   0..1, no tonemap)
  --backplate <FILE>               Composite a reference image under
                                   the volume (letterboxed; forces
                                   transparent accumulation; LDR
                                   formats only, EXR ignores it)
  --vary <FIELD=MIN,MAX>           Wedging (issue #13): vary a numeric
                                   Params field uniformly in [MIN,MAX]
                                   per variation (repeatable)
  --variations <N>                 Variation count for --vary runs
                                   (default 1); use $(variation) in
                                   --out for per-variation folders,
                                   each gets a preset.json sidecar
  --pack <LIST>                    Pack scalar channels into RGBA,
                                   comma-separated (max 4), e.g.
                                   --pack depth,flame_mask,smoke_mask,alpha;
                                   channels: off, depth, smoke_mask,
                                   flame_mask, temperature, alpha
  -h, --help                       Show this help
";

fn parse_cli() -> Result<Cli, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cli = Cli::default();
    let mut i = 0;
    let next_val = |args: &[String], i: &mut usize, flag: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i)
            .cloned()
            .ok_or_else(|| format!("{flag} requires a value"))
    };
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "-h" | "--help" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            "--headless" => cli.headless = true,
            "--preset" => cli.preset = Some(next_val(&args, &mut i, a)?),
            "--frames" => {
                cli.frames = next_val(&args, &mut i, a)?
                    .parse()
                    .map_err(|_| "bad --frames".to_string())?
            }
            "--warmup" => {
                cli.warmup = next_val(&args, &mut i, a)?
                    .parse()
                    .map_err(|_| "bad --warmup".to_string())?;
                cli.warmup_explicit = true;
            }
            "--width" => {
                cli.width = next_val(&args, &mut i, a)?
                    .parse()
                    .map_err(|_| "bad --width".to_string())?
            }
            "--height" => {
                cli.height = next_val(&args, &mut i, a)?
                    .parse()
                    .map_err(|_| "bad --height".to_string())?
            }
            "--out" => cli.out = PathBuf::from(next_val(&args, &mut i, a)?),
            "--snapshot" => cli.snapshot = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--azimuth" => {
                cli.azimuth_deg = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --azimuth".to_string())?,
                )
            }
            "--elevation" => {
                cli.elevation_deg = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --elevation".to_string())?,
                )
            }
            "--distance" => {
                cli.distance = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --distance".to_string())?,
                )
            }
            "--camera" => cli.camera = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--steps" => {
                cli.steps = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --steps".to_string())?,
                )
            }
            "--grid" => {
                cli.grid = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --grid".to_string())?,
                )
            }
            "--time-scale" => {
                cli.time_scale = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --time-scale".to_string())?,
                )
            }
            "--fov" => {
                cli.fov_deg = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --fov".to_string())?,
                )
            }
            "--seed" => {
                cli.seed = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --seed".to_string())?,
                )
            }
            "--dump-preset" => cli.dump_preset = Some(next_val(&args, &mut i, a)?),
            "--dump-thumbs" => cli.dump_thumbs = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--dump-out" => cli.dump_out = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--flipbook" => cli.flipbook = true,
            "--flip-cols" => {
                cli.flip_cols = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --flip-cols".to_string())?,
                )
            }
            "--fps" => {
                cli.fps = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --fps".to_string())?,
                )
            }
            "--loop-frames" => {
                cli.loop_frames = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --loop-frames".to_string())?,
                )
            }
            "--loop-mode" => {
                let v = next_val(&args, &mut i, a)?;
                cli.loop_mode = Some(params::LoopMode::parse(&v).ok_or_else(|| {
                    format!("bad --loop-mode '{v}' (expected repeat or seamless)")
                })?);
            }
            "--loop-blend" => {
                cli.loop_blend = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --loop-blend".to_string())?,
                )
            }
            "--keyframe" => {
                let v = next_val(&args, &mut i, a)?;
                parse_keyframe_spec(&v)?;
                cli.keyframes.push(v);
            }
            "--path-key" => {
                let v = next_val(&args, &mut i, a)?;
                parse_path_key_spec(&v)?;
                cli.path_keys.push(v);
            }
            "--emitter-color" => {
                let v = next_val(&args, &mut i, a)?;
                parse_emitter_color_spec(&v)?;
                cli.emitter_colors.push(v);
            }
            "--format" => {
                let v = next_val(&args, &mut i, a)?;
                cli.out_format = Some(ui::ExportFormat::parse(&v).ok_or_else(|| {
                    format!("bad --format '{v}' (expected png, jpg/jpeg, webp, gif, tga or exr)")
                })?);
            }
            "--set" => cli.sets.push(next_val(&args, &mut i, a)?),
            "--transparent" => cli.transparent = true,
            "--pass" => {
                let v = next_val(&args, &mut i, a)?;
                if !params::RENDER_PASSES.contains(&v.as_str()) {
                    return Err(format!(
                        "bad --pass '{v}' (expected beauty, depth, smoke_mask, flame_mask, emissive or temperature)"
                    ));
                }
                cli.pass = Some(v);
            }
            "--pack" => {
                let v = next_val(&args, &mut i, a)?;
                let channels: Vec<String> = v.split(',').map(|s| s.trim().to_string()).collect();
                if channels.len() > 4
                    || channels
                        .iter()
                        .any(|c| !params::PASS_CHANNELS.contains(&c.as_str()))
                {
                    return Err(format!(
                        "bad --pack '{v}' (expected up to 4 of: {})",
                        params::PASS_CHANNELS.join(", ")
                    ));
                }
                cli.pack = Some(channels);
            }
            "--backplate" => cli.backplate = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--vary" => cli.varies.push(next_val(&args, &mut i, a)?),
            "--variations" => {
                cli.variations = next_val(&args, &mut i, a)?
                    .parse()
                    .map_err(|_| "bad --variations".to_string())?
            }
            "--vdb-out" => cli.vdb_out = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--vdb-axis" => {
                let v = next_val(&args, &mut i, a)?;
                if v != "blender_zup" && v != "yup" {
                    return Err(format!(
                        "bad --vdb-axis '{v}' (expected blender_zup or yup)"
                    ));
                }
                cli.vdb_axis = Some(v);
            }
            "--vdb-velocity" => cli.vdb_velocity = true,
            "--vdb-unit-scale" => {
                cli.vdb_unit_scale = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --vdb-unit-scale".to_string())?,
                )
            }
            "--vdb-threshold" => {
                cli.vdb_threshold = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --vdb-threshold".to_string())?,
                )
            }
            "--import-vdb" => cli.import_vdb = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--import-frame" => {
                cli.import_frame = next_val(&args, &mut i, a)?
                    .parse()
                    .map_err(|_| "bad --import-frame".to_string())?
            }
            "--cache-out" => cli.cache_out = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--cache-in" => cli.cache_in = Some(PathBuf::from(next_val(&args, &mut i, a)?)),
            "--cache-frame" => {
                cli.cache_frame = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --cache-frame".to_string())?,
                )
            }
            "--cache-range" => {
                let v = next_val(&args, &mut i, a)?;
                let (a_s, b_s) = v
                    .split_once('-')
                    .ok_or_else(|| format!("bad --cache-range '{v}' (expected A-B, e.g. 30-40)"))?;
                let a: u32 = a_s
                    .trim()
                    .parse()
                    .map_err(|_| format!("bad --cache-range '{v}' (expected A-B)"))?;
                let b: u32 = b_s
                    .trim()
                    .parse()
                    .map_err(|_| format!("bad --cache-range '{v}' (expected A-B)"))?;
                if a > b {
                    return Err(format!(
                        "bad --cache-range '{v}': start frame {a} is after end frame {b}"
                    ));
                }
                cli.cache_range = Some((a, b));
            }
            "--cache-resume" => {
                cli.cache_resume = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --cache-resume".to_string())?,
                )
            }
            "--cache-max-mb" => {
                cli.cache_max_mb = Some(
                    next_val(&args, &mut i, a)?
                        .parse()
                        .map_err(|_| "bad --cache-max-mb".to_string())?,
                )
            }
            other => {
                if other.starts_with("--") {
                    return Err(format!("unknown option: {other}\n\n{HELP}"));
                }
                return Err(format!("unexpected argument: {other}\n\n{HELP}"));
            }
        }
        i += 1;
    }
    if cli.snapshot.is_some() {
        cli.headless = true;
    }
    Ok(cli)
}

/// Resolve a `--preset` value (name or JSON path) to params.  `merged` is
/// the deduplicated built-in + user preset list (`params::all_presets`).
fn load_preset_params(name: Option<&str>, merged: &[Preset]) -> (Params, String) {
    match name {
        None => {
            let p = merged.first().cloned().unwrap_or_else(|| Preset {
                name: "Campfire".into(),
                description: String::new(),
                tags: Vec::new(),
                category: String::new(),
                params: Params::default(),
            });
            let label = p.name.clone();
            (p.params, label)
        }
        Some(n) if n.to_lowercase().ends_with(".json") && Path::new(n).exists() => {
            // Accept BOTH shapes: shipped preset files are full Preset
            // objects ({name, description, params}); bare Params files
            // also load. (Previously only bare Params was tried, so
            // shipped preset files silently fell back to defaults.)
            // A bare Params object can never parse as Preset (missing
            // name/params), so the order is safe.
            let loaded = std::fs::read_to_string(n)
                .map_err(|e| e.to_string())
                .and_then(|t| {
                    if let Ok(mut p) = serde_json::from_str::<Preset>(&t) {
                        p.params.clamp();
                        Ok((p.params, p.name))
                    } else {
                        Params::from_json(&t)
                            .map_err(|e| e.to_string())
                            .map(|p| (p, n.to_string()))
                    }
                });
            match loaded {
                Ok(pair) => pair,
                Err(e) => {
                    eprintln!(
                        "warning: could not load preset file {n}: {e}; using Campfire defaults"
                    );
                    (Params::default(), "Campfire".into())
                }
            }
        }
        Some(n) => {
            let lower = n.to_lowercase();
            if let Some(p) = merged.iter().find(|p| p.name.to_lowercase() == lower) {
                return (p.params.clone(), p.name.clone());
            }
            if let Some(p) = merged
                .iter()
                .find(|p| p.name.to_lowercase().contains(&lower))
            {
                return (p.params.clone(), p.name.clone());
            }
            eprintln!("warning: unknown preset '{n}', using first preset");
            let d = merged.first().cloned().unwrap_or_else(|| Preset {
                name: "Campfire".into(),
                description: String::new(),
                tags: Vec::new(),
                category: String::new(),
                params: Params::default(),
            });
            let label = d.name.clone();
            (d.params, label)
        }
    }
}

// ------------------------------------------------------------- GPU init ----

/// Request GPU timestamp queries when the adapter supports them
/// (powers the GPU sim/render ms readout; gracefully absent otherwise).
fn timestamp_feature(adapter: &wgpu::Adapter) -> wgpu::Features {
    if adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        wgpu::Features::TIMESTAMP_QUERY
    } else {
        wgpu::Features::default()
    }
}

/// wgpu instance with the backend pinned on macOS: with both Vulkan
/// (MoltenVK) and Metal compiled in, wgpu's adapter ordering can pick
/// MoltenVK on machines that have a Vulkan loader installed — a slow
/// translation layer in front of Metal. `.with_env()` keeps
/// `WGPU_BACKEND` overrides working for debugging.
fn gpu_instance() -> wgpu::Instance {
    #[cfg(target_os = "macos")]
    let backends = wgpu::Backends::METAL;
    #[cfg(not(target_os = "macos"))]
    let backends = wgpu::Backends::PRIMARY;
    let descriptor = wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    }
    .with_env();
    wgpu::Instance::new(descriptor)
}

async fn init_gpu(
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let instance = gpu_instance();
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|e| {
            format!("no GPU adapter found ({e}). Spectrum needs a Vulkan/Metal/DX12 GPU.")
        })?;
    let info = adapter.get_info();
    eprintln!(
        "GPU: {} ({:?}, backend {:?})",
        info.name, info.device_type, info.backend
    );
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("spectrum device"),
            required_features: timestamp_feature(&adapter),
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("failed to create GPU device: {e}"))?;
    Ok((instance, adapter, device, queue))
}

/// Load the `--camera` file (issue #19 phase 2). An explicitly named
/// file that is missing/malformed is a hard error — silently falling
/// back to a default camera would render the wrong shot.
fn load_camera_file(cli: &Cli) -> Result<Option<crate::camera::CameraFile>, String> {
    match &cli.camera {
        None => Ok(None),
        Some(p) => crate::camera::CameraFile::load(p)
            .map(Some)
            .map_err(|e| format!("--camera {}: {e}", p.display())),
    }
}

/// Pose precedence (highest first): explicit --azimuth/--elevation/
/// --distance > --camera file > Camera::default_for(domain). Headless
/// never runs the smoothing update(), so clamp explicitly here.
fn camera_from_cli(
    cli: &Cli,
    file: Option<&crate::camera::CameraFile>,
    domain_size: f32,
) -> CameraRig {
    let mut rig = CameraRig::with_domain(domain_size);
    if let Some(f) = file {
        f.apply_to_rig(&mut rig, false);
    }
    if let Some(a) = cli.azimuth_deg {
        rig.goal.yaw = a.to_radians();
    }
    if let Some(e) = cli.elevation_deg {
        rig.goal.pitch = e.to_radians();
    }
    if let Some(d) = cli.distance {
        rig.goal.dist = d;
    }
    crate::camera::clamp_goal(&mut rig.goal, domain_size);
    rig.snap();
    rig
}

fn save_png(path: &Path, rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let img: image::ImageBuffer<image::Rgba<u8>, _> =
        image::ImageBuffer::from_raw(width, height, rgba)
            .ok_or_else(|| "frame size mismatch".to_string())?;
    img.save(path).map_err(|e| e.to_string())
}

/// Encode an RGBA frame as uncompressed 32-bit TGA (issue #17). TGA
/// truecolor is BGRA-ordered (swap R<->B below — the classic silent
/// wrong-colours trap) and descriptor 0x28 marks 8 alpha bits plus
/// top-row-first origin, matching our upright top-down buffer.
fn encode_tga(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || width > 0xFFFF || height > 0xFFFF {
        return Err(format!(
            "TGA size {width}x{height} out of range (1..=65535)"
        ));
    }
    let expect = width as usize * height as usize * 4;
    if rgba.len() != expect {
        return Err("frame size mismatch".to_string());
    }
    let mut out = Vec::with_capacity(18 + expect);
    out.push(0); // image id length
    out.push(0); // color map type
    out.push(2); // uncompressed truecolor
    out.extend_from_slice(&[0, 0, 0, 0, 0]); // cmap start (2) + length (2) + depth (1)
    out.extend_from_slice(&0u16.to_le_bytes()); // x origin
    out.extend_from_slice(&0u16.to_le_bytes()); // y origin
    out.extend_from_slice(&(width as u16).to_le_bytes());
    out.extend_from_slice(&(height as u16).to_le_bytes());
    out.push(32); // bits per pixel
    out.push(0x28); // 8 alpha bits | top-origin
    for px in rgba.as_chunks::<4>().0 {
        out.push(px[2]);
        out.push(px[1]);
        out.push(px[0]);
        out.push(px[3]);
    }
    Ok(out)
}

/// Load a backplate reference image as RGBA8 (issue #19 phase 3).
/// Any format the `image` crate can decode (png/jpeg/webp/gif).
fn load_plate_rgba(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let img = image::ImageReader::open(path)
        .map_err(|e| format!("backplate {}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("backplate {}: {e}", path.display()))?;
    let rgba = img.to_rgba8();
    Ok((rgba.as_raw().to_vec(), rgba.width(), rgba.height()))
}

/// Composite a backplate UNDER a transparent-mode frame in place
/// (issue #19 phase 3): letterbox-contain centred, edges clamped
/// (replicated), bilinear sampling. `rgba` is straight-alpha LDR
/// (rgb = premultiplied volume emission, a = coverage); output is
/// opaque. Shared by headless exports and GUI captures; the
/// viewport uses the GPU twin (`blit_plate.wgsl`) with identical
/// letterbox math.
fn composite_backplate(rgba: &mut [u8], width: u32, height: u32, plate: &[u8], pw: u32, ph: u32) {
    if pw == 0 || ph == 0 || width == 0 || height == 0 || plate.len() < (pw * ph * 4) as usize {
        return;
    }
    let (w, h) = (width as f32, height as f32);
    let (pwf, phf) = (pw as f32, ph as f32);
    let scale = (w / pwf).min(h / phf);
    let ox = (w - pwf * scale) * 0.5;
    let oy = (h - phf * scale) * 0.5;
    let sample = |u: f32, v: f32| -> [f32; 3] {
        let x = u.clamp(0.0, pwf - 1.0);
        let y = v.clamp(0.0, phf - 1.0);
        let (x0, y0) = (x.floor() as u32, y.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(pw - 1), (y0 + 1).min(ph - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let mut out = [0.0f32; 3];
        for c in 0..3 {
            let at = |xx: u32, yy: u32| plate[((yy * pw + xx) * 4) as usize + c] as f32 / 255.0;
            let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
            let bot = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
            out[c] = top * (1.0 - fy) + bot * fy;
        }
        out
    };
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) * 4) as usize;
            if idx + 3 >= rgba.len() {
                return;
            }
            let a = rgba[idx + 3] as f32 / 255.0;
            if a >= 0.999 {
                continue;
            }
            let pu = ((x as f32 + 0.5) - ox) / scale - 0.5;
            let pv = ((y as f32 + 0.5) - oy) / scale - 0.5;
            let p = sample(pu, pv);
            // Blend in linear space (matches the GPU viewport path,
            // where both textures are sampled as sRGB -> linear).
            for c in 0..3 {
                let vol_lin = srgb_to_linear(rgba[idx + c] as f32 / 255.0);
                let plate_lin = srgb_to_linear(p[c]);
                let v = linear_to_srgb(vol_lin + plate_lin * (1.0 - a));
                rgba[idx + c] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            rgba[idx + 3] = 255;
        }
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.max(0.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Encode one RGBA frame in the chosen export format (issue #30).
/// Validates size/length upfront — the JPEG/WebP encoders panic on
/// buffer-length mismatch, and this must never panic on user paths.
fn encode_frame(
    rgba: &[u8],
    width: u32,
    height: u32,
    format: ui::ExportFormat,
) -> Result<Vec<u8>, String> {
    use ui::ExportFormat;
    if width == 0 || height == 0 {
        return Err("frame size is zero".to_string());
    }
    let expect = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| "frame size overflow".to_string())?;
    if rgba.len() != expect {
        return Err("frame size mismatch".to_string());
    }
    match format {
        // EXR never reaches the u8 encoder: captures branch to the
        // Rgba16Float path (issue #17). Defensive arm only.
        ExportFormat::Exr => Err("EXR frames use the half-float capture path".to_string()),
        ExportFormat::Tga => encode_tga(rgba, width, height),
        ExportFormat::Png => {
            let img: image::ImageBuffer<image::Rgba<u8>, _> =
                image::ImageBuffer::from_raw(width, height, rgba)
                    .ok_or_else(|| "frame size mismatch".to_string())?;
            let mut buf = std::io::Cursor::new(Vec::new());
            img.write_to(&mut buf, image::ImageFormat::Png)
                .map_err(|e| e.to_string())?;
            Ok(buf.into_inner())
        }
        ExportFormat::Jpeg => {
            if width > 65535 || height > 65535 {
                return Err(format!(
                    "JPEG size {width}x{height} out of range (max 65535)"
                ));
            }
            // JPEG has no alpha: strip it (documented in the UI label).
            let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
            for px in rgba.as_chunks::<4>().0 {
                rgb.extend_from_slice(&px[0..3]);
            }
            let mut buf = std::io::Cursor::new(Vec::new());
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90);
            enc.encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
                .map_err(|e| e.to_string())?;
            Ok(buf.into_inner())
        }
        ExportFormat::WebP => {
            let mut buf = std::io::Cursor::new(Vec::new());
            image::codecs::webp::WebPEncoder::new_lossless(&mut buf)
                .encode(rgba, width, height, image::ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
            Ok(buf.into_inner())
        }
        ExportFormat::Gif => {
            if width > 65535 || height > 65535 {
                return Err(format!(
                    "GIF size {width}x{height} out of range (max 65535)"
                ));
            }
            let mut buf = std::io::Cursor::new(Vec::new());
            image::codecs::gif::GifEncoder::new_with_speed(&mut buf, 10)
                .encode(rgba, width, height, image::ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
            Ok(buf.into_inner())
        }
    }
}

fn save_frame(
    path: &Path,
    rgba: &[u8],
    width: u32,
    height: u32,
    format: ui::ExportFormat,
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, encode_frame(rgba, width, height, format)?).map_err(|e| e.to_string())
}

/// In-memory flipbook cap (padded sheet bytes), shared by headless
/// and GUI export (issue #21).
const FLIPBOOK_CAP_BYTES: u64 = 768 * 1024 * 1024;

/// Incremental flipbook packer (issue #21): allocates the padded
/// sheet once and tiles frames in as they arrive — headless renders
/// and the GUI export share this exact path. Layout is row-major,
/// first frame top-left (recorded in flipbook.json).
struct FlipbookPacker {
    sheet: Vec<u8>,
    cols: u32,
    rows: u32,
    frames_total: u32,
    frame_w: u32,
    frame_h: u32,
    fps: f32,
    preset: String,
    placed: u32,
}

impl FlipbookPacker {
    fn new(
        frames: u32,
        frame_w: u32,
        frame_h: u32,
        cols_opt: Option<u32>,
        fps: f32,
        preset: &str,
    ) -> Result<Self, String> {
        let cols = cols_opt
            .unwrap_or_else(|| (frames as f32).sqrt().ceil() as u32)
            .max(1);
        let rows = frames.div_ceil(cols).max(1);
        let total_w = cols
            .checked_mul(frame_w)
            .ok_or_else(|| "flipbook size overflow".to_string())?;
        let total_h = rows
            .checked_mul(frame_h)
            .ok_or_else(|| "flipbook size overflow".to_string())?;
        let bytes = (total_w as u64)
            .checked_mul(total_h as u64)
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| "flipbook size overflow".to_string())?;
        if bytes > FLIPBOOK_CAP_BYTES {
            return Err(format!(
                "flipbook would need {} MiB in memory; render fewer/smaller frames or drop --flipbook",
                bytes / (1024 * 1024)
            ));
        }
        Ok(Self {
            sheet: vec![0u8; bytes as usize],
            cols,
            rows,
            frames_total: frames,
            frame_w,
            frame_h,
            fps,
            preset: preset.to_string(),
            placed: 0,
        })
    }

    fn total_w(&self) -> u32 {
        self.cols * self.frame_w
    }

    fn total_h(&self) -> u32 {
        self.rows * self.frame_h
    }

    fn push_frame(&mut self, rgba: &[u8]) -> Result<(), String> {
        if self.placed >= self.frames_total {
            return Err("flipbook frame count exceeded".to_string());
        }
        let expect = self.frame_w as usize * self.frame_h as usize * 4;
        if rgba.len() != expect {
            return Err("frame size mismatch".to_string());
        }
        let i = self.placed;
        let cx = (i % self.cols) * self.frame_w;
        let cy = (i / self.cols) * self.frame_h;
        let tw = self.total_w() as usize;
        let row_bytes = self.frame_w as usize * 4;
        for y in 0..self.frame_h as usize {
            let src = y * row_bytes;
            let dst = ((cy as usize + y) * tw + cx as usize) * 4;
            self.sheet[dst..dst + row_bytes].copy_from_slice(&rgba[src..src + row_bytes]);
        }
        self.placed += 1;
        Ok(())
    }

    fn meta_json(&self) -> serde_json::Value {
        serde_json::json!({
            "cols": self.cols,
            "rows": self.rows,
            "frames": self.frames_total,
            "frame_width": self.frame_w,
            "frame_height": self.frame_h,
            "fps": self.fps,
            "preset": self.preset,
            "layout": "row-major, first frame top-left",
        })
    }

    /// Write flipbook.png + flipbook.json into `dir`; returns the
    /// sheet bytes too (GUI inspector reuses them without re-reading).
    fn finish(self, dir: &Path) -> Result<(PathBuf, Vec<u8>), String> {
        let sheet_path = dir.join("flipbook.png");
        save_png(&sheet_path, &self.sheet, self.total_w(), self.total_h())?;
        let meta_path = dir.join("flipbook.json");
        std::fs::write(
            &meta_path,
            serde_json::to_string_pretty(&self.meta_json()).unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        Ok((sheet_path, self.sheet))
    }
}

/// Half-float twin of `FlipbookPacker` for EXR flipbook sheets
/// (issue #17): same row-major tiling, u16 sheet, written as an
/// uncompressed EXR. Headless-only (the GUI inspector previews u8
/// PNG sheets); same 768 MiB in-memory cap on the padded sheet.
struct FlipbookPacker16 {
    sheet: Vec<u16>,
    cols: u32,
    rows: u32,
    frames_total: u32,
    frame_w: u32,
    frame_h: u32,
    fps: f32,
    preset: String,
    placed: u32,
}

impl FlipbookPacker16 {
    fn new(
        frames: u32,
        frame_w: u32,
        frame_h: u32,
        cols_opt: Option<u32>,
        fps: f32,
        preset: &str,
    ) -> Result<Self, String> {
        let cols = cols_opt
            .unwrap_or_else(|| (frames as f32).sqrt().ceil() as u32)
            .max(1);
        let rows = frames.div_ceil(cols).max(1);
        let total_w = cols
            .checked_mul(frame_w)
            .ok_or_else(|| "flipbook size overflow".to_string())?;
        let total_h = rows
            .checked_mul(frame_h)
            .ok_or_else(|| "flipbook size overflow".to_string())?;
        let bytes = (total_w as u64)
            .checked_mul(total_h as u64)
            .and_then(|v| v.checked_mul(8))
            .ok_or_else(|| "flipbook size overflow".to_string())?;
        if bytes > FLIPBOOK_CAP_BYTES {
            return Err(format!(
                "flipbook would need {} MiB in memory; render fewer/smaller frames or drop --flipbook",
                bytes / (1024 * 1024)
            ));
        }
        Ok(Self {
            sheet: vec![0u16; (bytes / 2) as usize],
            cols,
            rows,
            frames_total: frames,
            frame_w,
            frame_h,
            fps,
            preset: preset.to_string(),
            placed: 0,
        })
    }

    fn total_w(&self) -> u32 {
        self.cols * self.frame_w
    }

    fn total_h(&self) -> u32 {
        self.rows * self.frame_h
    }

    fn push_frame(&mut self, half: &[u16]) -> Result<(), String> {
        if self.placed >= self.frames_total {
            return Err("flipbook frame count exceeded".to_string());
        }
        let expect = self.frame_w as usize * self.frame_h as usize * 4;
        if half.len() != expect {
            return Err("frame size mismatch".to_string());
        }
        let i = self.placed;
        let cx = (i % self.cols) * self.frame_w;
        let cy = (i / self.cols) * self.frame_h;
        let tw = self.total_w() as usize;
        let row_px = self.frame_w as usize * 4;
        for y in 0..self.frame_h as usize {
            let src = y * row_px;
            let dst = ((cy as usize + y) * tw + cx as usize) * 4;
            self.sheet[dst..dst + row_px].copy_from_slice(&half[src..src + row_px]);
        }
        self.placed += 1;
        Ok(())
    }

    /// Write flipbook.exr + flipbook.json into `dir`.
    fn finish(self, dir: &Path) -> Result<PathBuf, String> {
        let (total_w, total_h) = (self.total_w(), self.total_h());
        let sheet_path = dir.join("flipbook.exr");
        exr::write_exr(&sheet_path, &self.sheet, total_w, total_h)?;
        let meta_path = dir.join("flipbook.json");
        let mut meta = serde_json::json!({
            "cols": self.cols,
            "rows": self.rows,
            "frames": self.frames_total,
            "frame_width": self.frame_w,
            "frame_height": self.frame_h,
            "fps": self.fps,
            "preset": self.preset,
            "layout": "row-major, first frame top-left",
        });
        meta["sheet_format"] = serde_json::json!("exr (half float, linear HDR)");
        std::fs::write(
            &meta_path,
            serde_json::to_string_pretty(&meta).unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        Ok(sheet_path)
    }
}

/// Render one linear-HDR frame into a fresh `Rgba16Float` target and
/// read its half bits back (EXR capture path, issue #17). Shared by
/// headless snapshot/sequence and the GUI export captures.
fn capture_exr_frame(
    engine: &mut Engine,
    par: &Params,
    camera: &CameraRig,
    width: u32,
    height: u32,
    steps_override: Option<u32>,
) -> Result<Vec<u16>, String> {
    let tex = engine.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("exr capture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = engine
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("exr capture render"),
        });
    engine.encode_volume_exr(
        &mut encoder,
        par,
        camera,
        &view,
        (width, height),
        steps_override,
    );
    engine.queue.submit([encoder.finish()]);
    engine
        .readback_rgba16f(&tex, width, height)
        .ok_or_else(|| "HDR readback failed".to_string())
}

/// Copy tile `idx` out of a packed sheet (inspector preview, #21).
/// Returns the tile size (frame_w, frame_h); `out` is resized to fit.
#[allow(dead_code)] // used by the GUI inspector (next commit in this series)
pub(crate) fn flipbook_crop(
    sheet: &[u8],
    total_w: u32,
    frame_w: u32,
    frame_h: u32,
    cols: u32,
    idx: u32,
    out: &mut Vec<u8>,
) -> Result<(u32, u32), String> {
    if cols == 0 {
        return Err("flipbook cols=0".to_string());
    }
    let cx = (idx % cols) * frame_w;
    let cy = (idx / cols) * frame_h;
    let row_bytes = frame_w as usize * 4;
    out.clear();
    out.reserve(row_bytes * frame_h as usize);
    for y in 0..frame_h as usize {
        let src = ((cy as usize + y) * total_w as usize + cx as usize) * 4;
        let end = src + row_bytes;
        if end > sheet.len() {
            return Err("flipbook crop out of bounds".to_string());
        }
        out.extend_from_slice(&sheet[src..end]);
    }
    Ok((frame_w, frame_h))
}

fn stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Civil date (proleptic Gregorian) from days since 1970-01-01
/// (Howard Hinnant's algorithm) — for export folder names.
fn civil_from_days(z0: i64) -> (i64, u32, u32) {
    let z = z0 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Per-render output folder name: `sequence_2026-12-13_112000` (UTC).
fn render_dir_name(flipbook: bool, stamp_secs: u64) -> String {
    let days = (stamp_secs / 86_400) as i64;
    let rem = stamp_secs % 86_400;
    let (y, mo, d) = civil_from_days(days);
    let kind = if flipbook { "flipbook" } else { "sequence" };
    format!(
        "{kind}_{y:04}-{mo:02}-{d:02}_{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Each GUI sequence/flipbook export gets its OWN subfolder under
/// the chosen export folder (no overwriting previous renders);
/// same-second collisions get a `-2`, `-3` suffix.
fn unique_render_dir(base: &Path, flipbook: bool, stamp_secs: u64) -> PathBuf {
    let stem = render_dir_name(flipbook, stamp_secs);
    let mut cand = base.join(&stem);
    let mut n = 2u32;
    while cand.exists() {
        cand = base.join(format!("{stem}-{n}"));
        n += 1;
    }
    cand
}

/// Estimated GPU memory (MiB) held by simulation field textures:
/// 7 × rgba16float volumes (vel×2, scalars×2, pressure×2, divergence)
/// plus the 128³ RGBA8 noise texture, plus the colored-smoke tint
/// pair (issue #25) when allocated.
fn vram_estimate_mb(res: u32, colored: bool) -> f32 {
    let tint = if colored {
        2.0 * (res as f64).powi(3) * 8.0
    } else {
        0.0
    };
    (7.0 * (res as f64).powi(3) * 8.0 + tint + 128f64.powi(3) * 4.0) as f32 / 1e6
}

/// (CPU % of total core capacity, resident RAM MiB); 0.0 = unavailable.
/// Windows and Linux are implemented; other platforms report 0 (the UI
/// then shows only the VRAM estimate).  `state` carries the previous
/// sample for the CPU-rate computation.
fn process_cpu_ram(state: &mut Option<(Instant, u64)>) -> (f32, f32) {
    // Only the Windows/Linux implementations below use the core count;
    // computing it unconditionally warns as unused on macOS.
    #[cfg(any(windows, target_os = "linux"))]
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1) as f64;
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[repr(C)]
        struct FileTime {
            lo: u32,
            hi: u32,
        }
        #[repr(C)]
        struct Pmc {
            cb: u32,
            faults: u32,
            peak_ws: usize,
            ws: usize,
            qpp: usize,
            qp: usize,
            qpn: usize,
            qn: usize,
            pf: usize,
            peak_pf: usize,
        }
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn GetProcessTimes(
                h: *mut c_void,
                c: *mut FileTime,
                e: *mut FileTime,
                k: *mut FileTime,
                u: *mut FileTime,
            ) -> i32;
        }
        #[link(name = "psapi")]
        unsafe extern "system" {
            fn GetProcessMemoryInfo(h: *mut c_void, p: *mut Pmc, cb: u32) -> i32;
        }
        unsafe {
            let h = GetCurrentProcess();
            let z = FileTime { lo: 0, hi: 0 };
            let (mut c, mut e, mut k, mut u) = (
                z,
                FileTime { lo: 0, hi: 0 },
                FileTime { lo: 0, hi: 0 },
                FileTime { lo: 0, hi: 0 },
            );
            let ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
            let mut pmc = Pmc {
                cb: std::mem::size_of::<Pmc>() as u32,
                faults: 0,
                peak_ws: 0,
                ws: 0,
                qpp: 0,
                qp: 0,
                qpn: 0,
                qn: 0,
                pf: 0,
                peak_pf: 0,
            };
            let mut ram = 0.0f32;
            if GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
                ram = pmc.ws as f32 / 1_048_576.0;
            }
            if ok == 0 {
                return (0.0, ram);
            }
            let ticks = ((k.hi as u64) << 32 | k.lo as u64) + ((u.hi as u64) << 32 | u.lo as u64);
            let now = Instant::now();
            let cpu = match state {
                Some((pt, pticks)) => {
                    let wall = now.duration_since(*pt).as_secs_f64();
                    if wall > 0.001 {
                        ticks.saturating_sub(*pticks) as f64 * 100e-9 / wall * 100.0 / cores
                    } else {
                        0.0
                    }
                }
                None => 0.0,
            };
            *state = Some((now, ticks));
            (cpu as f32, ram)
        }
    }
    #[cfg(target_os = "linux")]
    {
        let ticks = std::fs::read_to_string("/proc/self/stat")
            .ok()
            .and_then(|s| {
                let after = s.rsplit(')').next()?;
                let fields: Vec<&str> = after.split_whitespace().collect();
                // fields[0] is field 3 (state); utime=14 -> idx 11, stime=15 -> idx 12
                let utime: u64 = fields.get(11)?.parse().ok()?;
                let stime: u64 = fields.get(12)?.parse().ok()?;
                Some(utime + stime)
            });
        let ram = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("VmRSS:"))
                    .and_then(|v| v.trim().trim_end_matches(" kB").trim().parse::<f64>().ok())
            })
            .map(|kb| (kb / 1024.0) as f32)
            .unwrap_or(0.0);
        if let Some(ticks) = ticks {
            let now = Instant::now();
            let cpu = match state {
                Some((pt, pticks)) => {
                    let wall = now.duration_since(*pt).as_secs_f64();
                    if wall > 0.001 {
                        (ticks.saturating_sub(*pticks)) as f64 / 100.0 / wall * 100.0 / cores
                    } else {
                        0.0
                    }
                }
                None => 0.0,
            };
            *state = Some((now, ticks));
            return (cpu as f32, ram);
        }
        (0.0, ram)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = state;
        (0.0, 0.0)
    }
}

// --------------------------------------------------------------- headless ----

/// Apply `--set key=value` overrides to params (headless/scripting).
/// Keys are snake_case `Params` field names; values are JSON literals.
/// Parse `FIELD@FRAME=VALUE` for `--keyframe` (issue #12).
fn parse_keyframe_spec(spec: &str) -> Result<(String, u32, f32), String> {
    let (lhs, raw) = spec
        .rsplit_once('=')
        .ok_or_else(|| format!("--keyframe expects FIELD@FRAME=VALUE, got '{spec}'"))?;
    let (field, frame) = lhs
        .rsplit_once('@')
        .ok_or_else(|| format!("--keyframe expects FIELD@FRAME=VALUE, got '{spec}'"))?;
    let field = field.trim();
    if field.is_empty() {
        return Err("--keyframe field is empty".to_string());
    }
    let frame: u32 = frame
        .trim()
        .parse()
        .map_err(|_| format!("bad --keyframe frame '{}' (expected u32)", frame.trim()))?;
    let value: f32 = raw
        .trim()
        .parse()
        .map_err(|_| format!("bad --keyframe value '{}' (expected number)", raw.trim()))?;
    if !value.is_finite() {
        return Err("--keyframe value must be finite".to_string());
    }
    Ok((field.to_string(), frame, value))
}

/// Parse `EMITTER@FRAME=X,Y,Z` for `--path-key` (issue #8).
fn parse_path_key_spec(spec: &str) -> Result<(usize, u32, [f32; 3]), String> {
    let (lhs, raw) = spec
        .rsplit_once('=')
        .ok_or_else(|| format!("--path-key expects EMITTER@FRAME=X,Y,Z, got '{spec}'"))?;
    let (emitter, frame) = lhs
        .rsplit_once('@')
        .ok_or_else(|| format!("--path-key expects EMITTER@FRAME=X,Y,Z, got '{spec}'"))?;
    let emitter: usize = emitter.trim().parse().map_err(|_| {
        format!(
            "bad --path-key emitter '{}' (expected index)",
            emitter.trim()
        )
    })?;
    let frame: u32 = frame
        .trim()
        .parse()
        .map_err(|_| format!("bad --path-key frame '{}' (expected u32)", frame.trim()))?;
    let parts: Vec<&str> = raw.split(',').map(|s| s.trim()).collect();
    if parts.len() != 3 {
        return Err(format!(
            "bad --path-key position '{}' (expected X,Y,Z)",
            raw.trim()
        ));
    }
    let mut pos = [0.0f32; 3];
    for (i, part) in parts.iter().enumerate() {
        pos[i] = part
            .parse()
            .map_err(|_| format!("bad --path-key coordinate '{part}'"))?;
        if !pos[i].is_finite() {
            return Err("--path-key coordinates must be finite".to_string());
        }
    }
    Ok((emitter, frame, pos))
}

/// Parse `EMITTER=R,G,B` for `--emitter-color` (issue #25).
fn parse_emitter_color_spec(spec: &str) -> Result<(usize, [f32; 3]), String> {
    let (lhs, raw) = spec
        .split_once('=')
        .ok_or_else(|| format!("--emitter-color expects EMITTER=R,G,B, got '{spec}'"))?;
    let emitter: usize = lhs.trim().parse().map_err(|_| {
        format!(
            "bad --emitter-color emitter '{}' (expected index)",
            lhs.trim()
        )
    })?;
    let parts: Vec<&str> = raw.split(',').map(|s| s.trim()).collect();
    if parts.len() != 3 {
        return Err(format!("bad --emitter-color tint '{raw}' (expected R,G,B)"));
    }
    let mut tint = [0.0f32; 3];
    for (i, part) in parts.iter().enumerate() {
        tint[i] = part
            .parse()
            .map_err(|_| format!("bad --emitter-color component '{part}'"))?;
        if !tint[i].is_finite() {
            return Err("--emitter-color components must be finite".to_string());
        }
    }
    Ok((emitter, tint))
}

/// Adopt a cache manifest's recorded noise seed for exact scrub/
/// resume reproduction (issue #23 follow-up): the turbulence/detail
/// noise texture is engine state, so a preset seed mismatch would
/// otherwise silently diverge. Warns once per adoption.
fn adopt_cache_seed(engine: &mut Engine, par: &mut Params, manifest: &cache::CacheManifest) {
    if manifest.seed != par.seed {
        eprintln!(
            "warning: cache recorded with seed {}; adopting it for exact reproduction \
             (preset seed {})",
            manifest.seed, par.seed
        );
        engine.set_noise_seed(manifest.seed);
        par.seed = manifest.seed;
    }
}

fn apply_set_overrides(par: &mut Params, sets: &[String]) -> Result<(), String> {
    if sets.is_empty() {
        return Ok(());
    }
    let mut value = serde_json::to_value(par.clone()).map_err(|e| e.to_string())?;
    let obj = value
        .as_object_mut()
        .ok_or("params did not serialise to an object")?;
    for item in sets {
        let (key, raw) = item
            .split_once('=')
            .ok_or_else(|| format!("--set expects KEY=VALUE, got '{item}'"))?;
        let key = key.trim();
        if !obj.contains_key(key) {
            return Err(format!(
                "--set: unknown parameter '{key}' (use a snake_case Params field name, e.g. buoyancy, smoke_density, wind)"
            ));
        }
        let v: serde_json::Value = serde_json::from_str(raw.trim())
            .unwrap_or_else(|_| serde_json::Value::String(raw.trim().to_string()));
        obj.insert(key.to_string(), v);
    }
    *par = serde_json::from_value(value).map_err(|e| format!("--set value type error: {e}"))?;
    Ok(())
}

fn vdb_frame_path(out: &Path, frame: u32, frames: u32) -> PathBuf {
    let is_vdb = out.extension().is_some_and(|e| e == "vdb");
    if frames <= 1 && is_vdb {
        out.to_path_buf()
    } else {
        let dir: &Path = if is_vdb {
            out.parent().unwrap_or(Path::new("."))
        } else {
            out
        };
        dir.join(format!("frame_{frame:04}.vdb"))
    }
}

/// Re-express a sim-space (y-up) velocity vector in the VDB file's
/// axis convention (issue #20). The Blender Z-up transform maps sim
/// (x, y, z) to file (x, -z, y), so components become (vx, -vz, vy);
/// the Y-up preset is the identity. Scalar grids need no swizzle
/// (values attach to voxels); only vector components do.
fn swizzle_velocity(vx: f32, vy: f32, vz: f32, y_up: bool) -> (f32, f32, f32) {
    if y_up { (vx, vy, vz) } else { (vx, -vz, vy) }
}

/// Inverse of `swizzle_velocity` (issue #20 phase 2): file-axis velocity
/// components back to sim-space y-up.
fn unswizzle_velocity(fx: f32, fy: f32, fz: f32, y_up: bool) -> (f32, f32, f32) {
    if y_up { (fx, fy, fz) } else { (fx, fz, -fy) }
}

/// Build a GPU-ready raw half-float snapshot from parsed VDB grids
/// (issue #20 phase 2). Requires the `smoke`, `fuel` and `temperature`
/// grids; uses `velocity_x/y/z` when present (zero velocity otherwise).
/// The exported `temperature` grid is fuel-gated and scaled, so it is
/// un-scaled back here where the gate is non-zero (cold cells with
/// zero fuel lose their residual sub-unity temperature — documented
/// approximation; the binary snapshot cache is the exact path).
/// `vorticity` mirrors sources.wgsl's |curl| gate for the stored w
/// channel; pressure starts at zero (warm start re-converges).
fn frame_snapshot_from_vdb(
    file: &vdb::VdbFile,
    grid_res: u32,
    sim_frame: u64,
    sim_time: f32,
    domain_size: f32,
    vorticity: f32,
) -> Result<cache::FrameSnapshot, String> {
    let g = grid_res as usize;
    let n = g * g * g;
    let find = |name: &str| -> Result<&vdb::GridData, String> {
        let grid = file
            .grids
            .iter()
            .find(|gr| gr.name == name)
            .ok_or_else(|| {
                format!("VDB is missing required grid '{name}' (expected a Spectrum VDB export)")
            })?;
        if grid.dims != (grid_res, grid_res, grid_res) {
            return Err(format!(
                "VDB grid '{}' is {}x{}x{} but the simulation grid is {grid_res}³ (export and import with the same grid resolution)",
                name, grid.dims.0, grid.dims.1, grid.dims.2
            ));
        }
        Ok(grid)
    };
    let smoke = find("smoke")?;
    let fuel = find("fuel")?;
    let temperature = find("temperature")?;
    let vel_grids = ["velocity_x", "velocity_y", "velocity_z"];
    let has_vel = vel_grids
        .iter()
        .all(|nm| file.grids.iter().any(|gr| gr.name == *nm));
    let vel = if has_vel {
        Some([
            find("velocity_x")?,
            find("velocity_y")?,
            find("velocity_z")?,
        ])
    } else {
        None
    };
    let mut scalars = Vec::with_capacity(n * 3);
    for i in 0..n {
        let s = smoke.values[i].max(0.0);
        let f = fuel.values[i].max(0.0);
        let gate = (f * 1.3).clamp(0.0, 1.0);
        let t = if gate > 1e-6 {
            (temperature.values[i] / (gate * 1.2)).clamp(0.0, 2.0)
        } else {
            0.0
        };
        scalars.push(engine::encode_f16(s));
        scalars.push(engine::encode_f16(f));
        scalars.push(engine::encode_f16(t));
    }
    let mut vx = vec![0.0f32; n];
    let mut vy = vec![0.0f32; n];
    let mut vz = vec![0.0f32; n];
    if let Some([gx, gy, gz]) = vel {
        for i in 0..n {
            let (x, y, z) = unswizzle_velocity(gx.values[i], gy.values[i], gz.values[i], file.y_up);
            vx[i] = x;
            vy[i] = y;
            vz[i] = z;
        }
    }
    let mut velocity = Vec::with_capacity(n * 4);
    let h = domain_size / grid_res as f32;
    let inv2h = 1.0 / (2.0 * h);
    let edge = grid_res as i32 - 1;
    let cell_idx = |x: i32, y: i32, z: i32| -> usize {
        let cx = x.clamp(0, edge) as usize;
        let cy = y.clamp(0, edge) as usize;
        let cz = z.clamp(0, edge) as usize;
        cx + g * (cy + g * cz)
    };
    for z in 0..g {
        for y in 0..g {
            for x in 0..g {
                let i = x + g * (y + g * z);
                velocity.push(engine::encode_f16(vx[i]));
                velocity.push(engine::encode_f16(vy[i]));
                velocity.push(engine::encode_f16(vz[i]));
                let mut vort = 0.0f32;
                if vorticity > 0.001 && vel.is_some() {
                    // Same central-difference curl as sources.wgsl
                    // (only the magnitude is stored in vel.w).
                    let (xi, yi, zi) = (x as i32, y as i32, z as i32);
                    let xp = cell_idx(xi + 1, yi, zi);
                    let xm = cell_idx(xi - 1, yi, zi);
                    let yp = cell_idx(xi, yi + 1, zi);
                    let ym = cell_idx(xi, yi - 1, zi);
                    let zp = cell_idx(xi, yi, zi + 1);
                    let zm = cell_idx(xi, yi, zi - 1);
                    let cx = ((vy[zp] - vy[zm]) - (vz[yp] - vz[ym])) * inv2h;
                    let cy = ((vz[xp] - vz[xm]) - (vx[zp] - vx[zm])) * inv2h;
                    let cz = ((vx[yp] - vx[ym]) - (vy[xp] - vy[xm])) * inv2h;
                    vort = (cx * cx + cy * cy + cz * cz).sqrt();
                }
                velocity.push(engine::encode_f16(vort));
            }
        }
    }
    Ok(cache::FrameSnapshot {
        grid_res,
        sim_frame,
        sim_time,
        frame_index: 0,
        velocity,
        scalars,
        pressure: vec![engine::encode_f16(0.0); n],
        // VDB has no tint grids (phase 1): resumed fields render with
        // the legacy global smoke colour until emitters re-tint them.
        color: Vec::new(),
    })
}

/// Render the current engine state to a single image file (LDR through
/// the offscreen target + readback, or EXR through the linear HDR path).
#[allow(clippy::too_many_arguments)]
fn render_frame_to_file(
    engine: &mut Engine,
    offscreen: &wgpu::Texture,
    view: &wgpu::TextureView,
    eval: &Params,
    camera: &CameraRig,
    width: u32,
    height: u32,
    steps_override: Option<u32>,
    plate: &Option<(Vec<u8>, u32, u32)>,
    fmt: ui::ExportFormat,
    path: &Path,
) -> Result<(), String> {
    if fmt == ui::ExportFormat::Exr {
        let half = capture_exr_frame(engine, eval, camera, width, height, steps_override)?;
        exr::write_exr(path, &half, width, height)?;
        return Ok(());
    }
    let mut encoder = engine
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("headless render"),
        });
    engine.encode_volume(
        &mut encoder,
        eval,
        camera,
        view,
        (width, height),
        steps_override,
    );
    engine.queue.submit([encoder.finish()]);
    let mut rgba = engine
        .readback_rgba(offscreen, width, height)
        .ok_or("readback failed")?;
    if let Some((plate_rgba, pw, ph)) = plate {
        composite_backplate(&mut rgba, width, height, plate_rgba, *pw, *ph);
    }
    save_frame(path, &rgba, width, height, fmt)
}

/// Export the current simulation fields as an OpenVDB file.
/// Grids: `density` = smoke + flame density (so flames show by default
/// in Blender/Houdini viewers), `smoke`, `fuel`, `flame` (for Volume
/// Info emission wiring) and `temperature` (Kelvin/1000, fuel-gated),
/// plus optional signed `velocity_x/y/z` components (issue #20).
/// Axis preset and length-unit scale come from `params` (defaults
/// reproduce the legacy Blender file exactly, modulo the file UUID).
fn write_vdb_from_engine(engine: &Engine, path: &Path, params: &Params) -> Result<(), String> {
    let flame_threshold = params.flame_threshold;
    let domain_size = params.domain();
    let (smoke, fuel, temp) = engine
        .readback_scalars()
        .ok_or("scalar field readback failed")?;
    let g = engine.grid_res;
    // Flame density mirrors the renderer's shaping (without noise erosion):
    // fuel burning in hot gas is what viewers should see as flame volume.
    // Kept as its own `flame` grid too (Volume Info -> Emission route).
    let mut density = Vec::with_capacity(smoke.len());
    let mut flame = Vec::with_capacity(smoke.len());
    for i in 0..smoke.len() {
        let heat = temp[i].clamp(0.0, 1.0) * 1.35;
        let f = (fuel[i] * heat - flame_threshold * 0.55).max(0.0) * 1.6;
        flame.push(f);
        density.push(smoke[i] + f);
    }
    // Temperature grid: fuel-gated (only burning gas is hot) and stored as
    // Kelvin/1000 — Blender's Principled Volume Temperature *Attribute*
    // path multiplies attribute values by 1000 (proven in
    // docs/VDB_BLENDER.md), so 0..2.4 here means 0..2400 K there.
    let temp_scaled: Vec<f32> = temp
        .iter()
        .zip(fuel.iter())
        .map(|(t, f)| t * (f * 1.3).clamp(0.0, 1.0) * 1.2)
        .collect();
    let threshold = params.vdb_threshold;
    let mut grids = vec![
        vdb::GridData {
            name: "density".into(),
            dims: (g, g, g),
            values: density,
            signed: false,
            threshold,
        },
        vdb::GridData {
            name: "smoke".into(),
            dims: (g, g, g),
            values: smoke,
            signed: false,
            threshold,
        },
        vdb::GridData {
            name: "fuel".into(),
            dims: (g, g, g),
            values: fuel,
            signed: false,
            threshold,
        },
        vdb::GridData {
            name: "flame".into(),
            dims: (g, g, g),
            values: flame,
            signed: false,
            threshold,
        },
        vdb::GridData {
            name: "temperature".into(),
            dims: (g, g, g),
            values: temp_scaled,
            signed: false,
            threshold,
        },
    ];
    if params.vdb_velocity {
        let (vx, vy, vz) = engine
            .readback_velocity()
            .ok_or("velocity field readback failed")?;
        let y_up = params.vdb_y_up();
        let (mut fx, mut fy, mut fz) = (
            Vec::with_capacity(vx.len()),
            Vec::with_capacity(vx.len()),
            Vec::with_capacity(vx.len()),
        );
        for i in 0..vx.len() {
            let (x, y, z) = swizzle_velocity(vx[i], vy[i], vz[i], y_up);
            fx.push(x);
            fy.push(y);
            fz.push(z);
        }
        grids.push(vdb::GridData {
            name: "velocity_x".into(),
            dims: (g, g, g),
            values: fx,
            signed: true,
            threshold,
        });
        grids.push(vdb::GridData {
            name: "velocity_y".into(),
            dims: (g, g, g),
            values: fy,
            signed: true,
            threshold,
        });
        grids.push(vdb::GridData {
            name: "velocity_z".into(),
            dims: (g, g, g),
            values: fz,
            signed: true,
            threshold,
        });
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // Unit scale multiplies the voxel size only (issue #20).
    let cell = domain_size / g as f32 * params.vdb_unit_scale_sanitized();
    vdb::write_vdb_axis(path, &grids, cell, params.vdb_y_up()).map_err(|e| e.to_string())
}

/// Render deterministic 320x180 thumbnails for every built-in preset
/// into `dir` (issue #26 phase 2) and write the pack index next to
/// `dir`. Fixed warmup/size/default-camera keep regeneration
/// reproducible on the same GPU+driver.
fn dump_thumbs(dir: &Path) -> Result<(), String> {
    let builtins = params::builtin_presets();
    let (_instance, adapter, device, queue) = pollster::block_on(init_gpu(None))?;
    let mut engine = Engine::new(device, queue, adapter.get_info());
    engine.set_render_format(wgpu::TextureFormat::Rgba8UnormSrgb);
    let (width, height) = (320u32, 180u32);
    let offscreen = engine.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("thumbnail render target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = offscreen.create_view(&wgpu::TextureViewDescriptor::default());
    let default_cli = Cli::default();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for p in &builtins {
        let mut par = p.params.clone();
        par.clamp();
        if engine.grid_res != par.grid_res {
            engine.alloc_grid(par.grid_res);
        }
        engine.set_noise_seed(par.seed);
        engine.reset();
        let dt = par.frame_dt().max(1e-4);
        // Explosion presets (issue #35) are captured shortly after
        // ignition so the thumb shows the blast, not its dissipation;
        // steady presets keep the legacy 300-step capture.
        let steps = match par.explosions.iter().map(|e| e.ignition_frame).max() {
            Some(last_ignition) => last_ignition.saturating_add(40),
            None => 300,
        };
        for _ in 0..steps {
            let eval = par.evaluated_at(engine.sim_frame.wrapping_add(1) as f32);
            engine.step(&eval, dt);
        }
        let camera = camera_from_cli(&default_cli, None, par.domain());
        let eval = par.evaluated_at(engine.sim_frame as f32);
        let mut encoder = engine
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("thumbnail render"),
            });
        engine.encode_volume(&mut encoder, &eval, &camera, &view, (width, height), None);
        engine.queue.submit([encoder.finish()]);
        let rgba = engine
            .readback_rgba(&offscreen, width, height)
            .ok_or("thumbnail readback failed")?;
        let out = dir.join(format!("{}.png", params::preset_file_stem(&p.name)));
        save_frame(&out, &rgba, width, height, ui::ExportFormat::Png)?;
        eprintln!("thumb '{}' -> {}", p.name, out.display());
    }
    // Pack index next to the thumbs dir (presets/index.json for the
    // shipped library at presets/thumbs/).
    let index_dir = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let index_path = index_dir.join("index.json");
    std::fs::write(
        &index_path,
        format!("{}\n", params::preset_index_json(&builtins)),
    )
    .map_err(|e| e.to_string())?;
    eprintln!("preset index -> {}", index_path.display());
    Ok(())
}

/// Apply one sampled variation value to a numeric `Params` field
/// (issue #13 phase 2). Returns false for fields that cannot be
/// varied (non-numeric / unknown). Integer fields round; the
/// subsequent `Params::clamp()` enforces documented ranges.
fn apply_variation_value(par: &mut Params, field: &str, v: f64) -> bool {
    let f = v as f32;
    match field {
        "buoyancy" => par.buoyancy = f,
        "vorticity" => par.vorticity = f,
        "drag" => par.drag = f,
        "turbulence" => par.turbulence = f,
        "turbulence_scale" => par.turbulence_scale = f,
        "turbulence_speed" => par.turbulence_speed = f,
        "time_scale" => par.time_scale = f,
        "smoke_density" => par.smoke_density = f,
        "flame_intensity" => par.flame_intensity = f,
        "flame_bias" => par.flame_bias = f,
        "flame_threshold" => par.flame_threshold = f,
        "smoke_flame_light" => par.smoke_flame_light = f,
        "ambient_light" => par.ambient_light = f,
        "sun_light" => par.sun_light = f,
        "smoke_shadow" => par.smoke_shadow = f,
        "detail" => par.detail = f,
        "detail_scale" => par.detail_scale = f,
        "exposure" => par.exposure = f,
        "smoke_dissipation" => par.smoke_dissipation = f,
        "fuel_dissipation" => par.fuel_dissipation = f,
        "temp_cooling" => par.temp_cooling = f,
        "burn_rate" => par.burn_rate = f,
        "heat_release" => par.heat_release = f,
        "smoke_yield" => par.smoke_yield = f,
        "camera_fov_deg" => par.camera_fov_deg = f,
        "raymarch_steps" => par.raymarch_steps = v.round().clamp(0.0, u32::MAX as f64) as u32,
        "seed" => par.seed = v.round().clamp(0.0, u32::MAX as f64) as u32,
        "grid_res" => par.grid_res = v.round().clamp(0.0, u32::MAX as f64) as u32,
        _ => return false,
    }
    true
}

/// xorshift64* draw in [0, 1) (issue #13 wedging RNG — hand-rolled,
/// no new crate per D-004; same family as the noise-seed mixer).
fn variation_next(state: &mut u64) -> f64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    let v = x.wrapping_mul(0x2545F4914F6CDD1D);
    ((v >> 11) as f64) / (1u64 << 53) as f64
}

/// Build the per-variation parameter sets for a headless run
/// (issue #13 phase 2). Deterministic: variation i draws from an
/// RNG seeded by the base `seed` + index, so the same seed and
/// ranges reproduce the same batch. No `--vary` = the base params
/// unchanged (single-element list). Each set is clamped.
fn build_variations(base: &Params, cli: &Cli) -> Result<Vec<Params>, String> {
    if cli.varies.is_empty() {
        return Ok(vec![base.clone()]);
    }
    // Parse + validate specs up front (fail before any render).
    let mut parsed: Vec<(String, f64, f64)> = Vec::new();
    for spec in &cli.varies {
        let (field, range) = spec
            .split_once('=')
            .ok_or_else(|| format!("--vary expects FIELD=MIN,MAX, got '{spec}'"))?;
        let (lo_s, hi_s) = range
            .split_once(',')
            .ok_or_else(|| format!("--vary expects FIELD=MIN,MAX, got '{spec}'"))?;
        let lo: f64 = lo_s
            .trim()
            .parse()
            .map_err(|_| format!("--vary bad MIN in '{spec}'"))?;
        let hi: f64 = hi_s
            .trim()
            .parse()
            .map_err(|_| format!("--vary bad MAX in '{spec}'"))?;
        if !lo.is_finite() || !hi.is_finite() || lo > hi {
            return Err(format!(
                "--vary range must be finite MIN<=MAX, got '{spec}'"
            ));
        }
        let mut probe = base.clone();
        if !apply_variation_value(&mut probe, field.trim(), lo) {
            return Err(format!(
                "--vary: '{field}' is not a varyable numeric parameter (try buoyancy, turbulence, smoke_density, flame_intensity, exposure, seed…)"
            ));
        }
        parsed.push((field.trim().to_string(), lo, hi));
    }
    let count = cli.variations.max(1) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let mut p = base.clone();
        let mut state = (base.seed as u64)
            .wrapping_add(0x9E3779B97F4A7C15)
            .wrapping_add((i as u64).wrapping_mul(0x2545F4914F6CDD1D));
        // One warm-up draw decorrelates index 0 from the raw mixer.
        let _ = variation_next(&mut state);
        for (field, lo, hi) in &parsed {
            let u = variation_next(&mut state);
            let v = lo + u * (hi - lo);
            apply_variation_value(&mut p, field, v);
        }
        p.clamp();
        out.push(p);
    }
    Ok(out)
}

/// Expand `$(variation)` in an output path (issue #13). With
/// multiple variations and no token: directory paths gain a
/// `varNN/` component; file paths gain a `_varNN` stem suffix.
fn variation_path(path: &Path, index: usize, multi: bool) -> PathBuf {
    let tag = format!("var{index:02}");
    let text = path.to_string_lossy();
    if text.contains("$(variation)") {
        return PathBuf::from(text.replace("$(variation)", &tag));
    }
    if !multi {
        return path.to_path_buf();
    }
    match path.extension() {
        Some(ext) => {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            path.with_file_name(format!("{stem}_{tag}.{}", ext.to_string_lossy()))
        }
        None => path.join(tag),
    }
}

fn run_headless(cli: Cli) -> Result<(), String> {
    // Cache/import option validation (issues #20/#23): clean early errors.
    if (cli.cache_frame.is_some() || cli.cache_range.is_some() || cli.cache_resume.is_some())
        && cli.cache_in.is_none()
    {
        return Err("--cache-frame/--cache-range/--cache-resume require --cache-in <DIR>".into());
    }
    if cli.cache_frame.is_some() && cli.cache_range.is_some() {
        return Err("use either --cache-frame or --cache-range, not both".into());
    }
    if cli.cache_resume.is_some() && (cli.cache_frame.is_some() || cli.cache_range.is_some()) {
        return Err("--cache-resume cannot be combined with --cache-frame/--cache-range".into());
    }
    if cli.cache_in.is_some() && cli.import_vdb.is_some() {
        return Err("--cache-in cannot be combined with --import-vdb".into());
    }
    if cli.cache_in.is_some()
        && (cli.cache_frame.is_some() || cli.cache_range.is_some())
        && (cli.flipbook || cli.vdb_out.is_some())
    {
        return Err(
            "cached-frame export (--cache-frame/--cache-range) supports raster --out/--snapshot only (no --flipbook/--vdb-out)"
                .into(),
        );
    }
    let merged = params::all_presets();
    let (mut par, preset_name) = load_preset_params(cli.preset.as_deref(), &merged);
    if let Some(g) = cli.grid {
        if g > 256 {
            eprintln!(
                "warning: --grid {g} exceeds the 256-cell GPU texture limit; clamping to 256"
            );
        }
        par.grid_res = g;
    }
    if let Some(ts) = cli.time_scale {
        par.time_scale = ts;
    }
    apply_set_overrides(&mut par, &cli.sets)?;
    // Camera file (issue #19): pose via camera_from_cli below; its
    // fov_deg layers over preset/--set here, under explicit --fov.
    let cam_file = load_camera_file(&cli)?;
    if let Some(f) = cam_file.as_ref().and_then(|c| c.fov_deg) {
        par.camera_fov_deg = f;
    }
    // Explicit --fov/--seed/--fps/--loop-frames win over preset and --set.
    if let Some(f) = cli.fov_deg {
        par.camera_fov_deg = f;
    }
    if let Some(s) = cli.seed {
        par.seed = s;
    }
    if let Some(f) = cli.fps {
        par.fps = f;
    }
    if let Some(l) = cli.loop_frames {
        par.loop_frames = l;
    }
    if let Some(m) = cli.loop_mode {
        par.loop_mode = m;
    }
    if let Some(b) = cli.loop_blend {
        par.loop_blend_frames = b;
    }
    // Animation CLI parity (issues #8/#12): keys are added after
    // preset/--set values, so they coexist with authored tracks.
    for spec in &cli.keyframes {
        let (field, frame, value) = parse_keyframe_spec(spec)?;
        if !par.add_key(&field, frame, value) {
            return Err(format!(
                "--keyframe: unknown/non-animatable field '{field}' (use the names \
                 listed in --help; indexed names must refer to an existing object)"
            ));
        }
    }
    for spec in &cli.path_keys {
        let (emitter, frame, position) = parse_path_key_spec(spec)?;
        let Some(e) = par.emitters.get_mut(emitter) else {
            return Err(format!(
                "--path-key: emitter {emitter} does not exist (preset has {})",
                par.emitters.len()
            ));
        };
        e.path.push(params::PathKey { frame, position });
    }
    // Colored smoke (issue #25): explicit tints imply the feature on.
    for spec in &cli.emitter_colors {
        let (emitter, tint) = parse_emitter_color_spec(spec)?;
        let Some(e) = par.emitters.get_mut(emitter) else {
            return Err(format!(
                "--emitter-color: emitter {emitter} does not exist (preset has {})",
                par.emitters.len()
            ));
        };
        e.smoke_color = tint;
        par.colored_smoke = true;
    }
    if cli.transparent {
        par.transparent_background = true;
    }
    // Backplate (issue #19 phase 3): forces transparent accumulation
    // so the plate composites underneath; LDR formats only.
    let plate = match &cli.backplate {
        Some(p) => {
            par.transparent_background = true;
            Some(load_plate_rgba(p)?)
        }
        None => None,
    };
    // Explicit VDB flags win over preset and --set (issue #20).
    if let Some(axis) = &cli.vdb_axis {
        par.vdb_axis = axis.clone();
    }
    if cli.vdb_velocity {
        par.vdb_velocity = true;
    }
    if let Some(s) = cli.vdb_unit_scale {
        par.vdb_unit_scale = s;
    }
    if let Some(t) = cli.vdb_threshold {
        par.vdb_threshold = t;
    }
    // Explicit pass/pack win over preset and --set (issue #16).
    if let Some(p) = &cli.pass {
        par.render_pass = p.clone();
    }
    if let Some(pack) = &cli.pack {
        par.pass_pack = pack.clone();
    }
    par.clamp();
    let steps_override = cli.steps.map(|s| s.clamp(16, 384));

    let (_instance, _adapter, device, queue) = pollster::block_on(init_gpu(None))?;
    let info_name = "(headless)";
    let _ = info_name;
    let mut engine = Engine::new(device, queue, _adapter.get_info());
    if engine.grid_res != par.grid_res {
        engine.alloc_grid(par.grid_res);
    }
    engine.set_noise_seed(par.seed);
    engine.set_render_format(wgpu::TextureFormat::Rgba8UnormSrgb);

    let width = cli.width.max(8);
    let height = cli.height.max(8);
    let max_dim = engine.device.limits().max_texture_dimension_2d;
    if width > max_dim || height > max_dim {
        return Err(format!(
            "render size {width}x{height} exceeds this GPU's {max_dim}px texture limit; try --width 4096 or smaller"
        ));
    }
    if width > 4096 || height > 4096 {
        eprintln!(
            "warning: rendering beyond 4096px ({width}x{height}) — expect slow frames on most GPUs"
        );
    }
    let offscreen = engine.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless render target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = offscreen.create_view(&wgpu::TextureViewDescriptor::default());

    // Variation batch (issue #13 phase 2): one render per sampled
    // parameter set; without --vary this is a single-element loop
    // over the base params, behavior-identical to pre-wedging runs.
    let variations = build_variations(&par, &cli)?;
    let multi = variations.len() > 1;
    for (vi, vpar) in variations.iter().enumerate() {
        let mut par = vpar.clone();
        if engine.grid_res != par.grid_res {
            engine.alloc_grid(par.grid_res);
        }
        engine.set_noise_seed(par.seed);
        engine.reset();
        let out_dir = variation_path(&cli.out, vi, multi);
        let snapshot_path = cli.snapshot.as_ref().map(|s| variation_path(s, vi, multi));
        let vdb_path = cli.vdb_out.as_ref().map(|s| variation_path(s, vi, multi));
        if !cli.varies.is_empty() {
            // Effective-preset sidecar BEFORE rendering (issue #13):
            // rerunning with --preset <sidecar> reproduces this
            // variation exactly.
            let sidecar = match &snapshot_path {
                Some(s) => s.with_extension("json"),
                None => out_dir.join("preset.json"),
            };
            if let Some(parent) = sidecar.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&sidecar, format!("{}\n", par.to_json())).map_err(|e| e.to_string())?;
            eprintln!("variation {vi} preset -> {}", sidecar.display());
        }
        let camera = camera_from_cli(&cli, cam_file.as_ref(), par.domain());
        let dt = par.frame_dt().max(1e-4);

        // Issue #20 phase 2: restore sim fields from a Spectrum VDB.
        if let Some(vdb_in) = &cli.import_vdb {
            let file = vdb::read_vdb(vdb_in)?;
            let sim_frame = cli.import_frame as u64;
            let sim_time = sim_frame as f32 * dt;
            let snap = frame_snapshot_from_vdb(
                &file,
                par.grid_res,
                sim_frame,
                sim_time,
                par.domain(),
                par.vorticity,
            )?;
            if !file.grids.iter().any(|gr| gr.name == "velocity_x") {
                eprintln!(
                    "warning: VDB has no velocity_x/y/z grids; importing with zero velocity (export with --vdb-velocity to include them)"
                );
            }
            engine.restore_frame_snapshot(&snap)?;
            eprintln!(
                "vdb imported: {} grids from {} into {}³ (frame {} t={:.2}s, cell {:.4})",
                file.grids.len(),
                vdb_in.display(),
                par.grid_res,
                snap.sim_frame,
                snap.sim_time,
                file.cell
            );
        }

        // Issue #23 phase 1: cached-frame scrub/export (no simulation).
        if let Some(cache_dir) = &cli.cache_in
            && (cli.cache_frame.is_some() || cli.cache_range.is_some())
        {
            let manifest = cache::load_manifest(cache_dir)?;
            if engine.grid_res != manifest.grid_res {
                engine.alloc_grid(manifest.grid_res);
            }
            adopt_cache_seed(&mut engine, &mut par, &manifest);
            let indices: Vec<u32> = match (cli.cache_frame, cli.cache_range) {
                (Some(n), _) => vec![n],
                (_, Some((a, b))) => (a..=b).collect(),
                _ => unreachable!(),
            };
            if snapshot_path.is_some() && indices.len() != 1 {
                return Err(
                    "--snapshot needs a single cached frame; use --cache-frame <N> (or --out for a range)"
                        .into(),
                );
            }
            let fmt = cli.out_format.unwrap_or_default();
            for idx in indices {
                let snap = cache::load_snapshot_frame(cache_dir, &manifest, idx)?;
                engine.restore_frame_snapshot(&snap)?;
                let eval = par.evaluated_at(engine.sim_frame as f32);
                if let Some(snap_out) = &snapshot_path {
                    let sp = snap_out.with_extension(fmt.extension());
                    render_frame_to_file(
                        &mut engine,
                        &offscreen,
                        &view,
                        &eval,
                        &camera,
                        width,
                        height,
                        steps_override,
                        &plate,
                        fmt,
                        &sp,
                    )?;
                    eprintln!(
                        "snapshot saved: {} (cache frame {idx}, sim_frame {} t={:.2}s)",
                        sp.display(),
                        engine.sim_frame,
                        engine.sim_time
                    );
                } else {
                    let path = out_dir.join(format!("frame_{idx:04}.{}", fmt.extension()));
                    render_frame_to_file(
                        &mut engine,
                        &offscreen,
                        &view,
                        &eval,
                        &camera,
                        width,
                        height,
                        steps_override,
                        &plate,
                        fmt,
                        &path,
                    )?;
                    eprintln!(
                        "cache frame {idx} -> {} (sim_frame {} t={:.2}s)",
                        path.display(),
                        engine.sim_frame,
                        engine.sim_time
                    );
                }
            }
            continue;
        }

        // Issue #23 phase 1: resume stepping from a cached frame.
        if let (Some(cache_dir), Some(resume_idx)) = (&cli.cache_in, cli.cache_resume) {
            let manifest = cache::load_manifest(cache_dir)?;
            if engine.grid_res != manifest.grid_res {
                engine.alloc_grid(manifest.grid_res);
            }
            adopt_cache_seed(&mut engine, &mut par, &manifest);
            let snap = cache::load_snapshot_frame(cache_dir, &manifest, resume_idx)?;
            engine.restore_frame_snapshot(&snap)?;
            eprintln!(
                "resumed from cache frame {resume_idx} (sim_frame {} t={:.2}s)",
                engine.sim_frame, engine.sim_time
            );
            let (sm, fu, te, ve, nz, cy, ty, vy) = engine.field_stats(par.domain());
            eprintln!(
                "fields restored: smoke max {sm:.3} fuel max {fu:.3} temp max {te:.3} |vel| max {ve:.2} vy max {vy:.2} nonzero {nz} smoke centroidY {cy:.2} topY {ty:.2}"
            );
        }

        // Issue #23 phase 1: optional snapshot recording.
        let mut recorder: Option<cache::CacheRecorder> = match &cli.cache_out {
            Some(dir) => {
                let dir = variation_path(dir, vi, multi);
                let max_mb = cli.cache_max_mb.unwrap_or(cache::DEFAULT_CACHE_MAX_MB);
                Some(cache::CacheRecorder::create(
                    &dir,
                    par.grid_res,
                    par.fps,
                    dt,
                    par.seed,
                    par.domain(),
                    max_mb,
                )?)
            }
            None => None,
        };
        let record_cache_frame = |recorder: &mut Option<cache::CacheRecorder>,
                                  index: u32,
                                  engine: &Engine| {
            if let Some(rec) = recorder.as_mut()
                && !rec.stopped
            {
                match rec.record(engine, index, None) {
                    Ok(true) => {}
                    Ok(false) => eprintln!(
                        "warning: cache cap {:.0} MB reached; recording stopped at frame {index}",
                        rec.cap_mb()
                    ),
                    Err(e) => {
                        eprintln!(
                            "warning: cache record failed at frame {index}: {e}; recording stopped"
                        );
                        rec.stopped = true;
                    }
                }
            }
        };

        // Resume modes restore fields BEFORE warmup; silently
        // stepping the default 120 warmup frames would destroy the
        // resumed state (issue #23 follow-up). Explicit --warmup wins.
        let effective_warmup =
            if (cli.import_vdb.is_some() || cli.cache_resume.is_some()) && !cli.warmup_explicit {
                0
            } else {
                cli.warmup
            };
        eprintln!(
            "preset '{preset_name}' grid {} warmup {} frames {} -> {}",
            par.grid_res,
            effective_warmup,
            cli.frames,
            out_dir.display()
        );
        let t0 = Instant::now();
        for _ in 0..effective_warmup {
            // Keyframe tracks are evaluated for the frame being produced
            // (issue #12); warmup is a normal forward run, but loop
            // resets stay off until the export loop starts.
            let eval = par.evaluated_at(engine.sim_frame.wrapping_add(1) as f32);
            engine.step(&eval, dt);
        }
        eprintln!(
            "warmup done in {:.1}s (sim t={:.2}s)",
            t0.elapsed().as_secs_f32(),
            engine.sim_time
        );
        {
            let (sm, fu, te, ve, nz, cy, ty, vy) = engine.field_stats(par.domain());
            eprintln!(
                "fields after warmup: smoke max {sm:.3} fuel max {fu:.3} temp max {te:.3} |vel| max {ve:.2} vy max {vy:.2} nonzero {nz} smoke centroidY {cy:.2} topY {ty:.2}"
            );
        }

        if let Some(snap) = &snapshot_path {
            let fmt = cli.out_format.unwrap_or_default();
            let snap_path = snap.with_extension(fmt.extension());
            let eval = par.evaluated_at(engine.sim_frame as f32);
            record_cache_frame(&mut recorder, 0, &engine);
            if fmt == ui::ExportFormat::Exr {
                // Linear HDR half-float path (issue #17).
                let half =
                    capture_exr_frame(&mut engine, &eval, &camera, width, height, steps_override)?;
                exr::write_exr(&snap_path, &half, width, height)?;
            } else {
                let mut encoder =
                    engine
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("headless render"),
                        });
                engine.encode_volume(
                    &mut encoder,
                    &eval,
                    &camera,
                    &view,
                    (width, height),
                    steps_override,
                );
                engine.queue.submit([encoder.finish()]);
                let mut rgba = engine
                    .readback_rgba(&offscreen, width, height)
                    .ok_or("readback failed")?;
                if let Some((plate_rgba, pw, ph)) = &plate {
                    composite_backplate(&mut rgba, width, height, plate_rgba, *pw, *ph);
                }
                save_frame(&snap_path, &rgba, width, height, fmt)?;
            }
            eprintln!("snapshot saved: {}", snap_path.display());
            if let Some(vdb_out) = &vdb_path {
                let path = vdb_frame_path(vdb_out, 0, 1);
                write_vdb_from_engine(&engine, &path, &eval)?;
                eprintln!("vdb saved: {}", path.display());
            }
            if let Some(rec) = recorder.take() {
                let dir_disp = rec.dir.display().to_string();
                let cap = rec.cap_mb();
                let truncated = rec.manifest.truncated;
                let m = rec.finish()?;
                eprintln!(
                    "cache: {} frames, {:.1} MB / cap {:.0} MB -> {}",
                    m.frames.len(),
                    m.total_bytes as f32 / (1024.0 * 1024.0),
                    cap,
                    dir_disp
                );
                if truncated {
                    eprintln!("warning: cache recording stopped at the cap (--cache-max-mb)");
                }
            }
            continue;
        }

        std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
        let out_fmt = cli.out_format.unwrap_or_default();
        // Flipbook mode tiles frames into one sheet in memory (issue #21
        // packer; cap checked on the padded sheet size inside new()).
        // EXR flipbooks take the half-float twin packer (issue #17).
        let mut flip_packer16: Option<FlipbookPacker16> =
            if cli.flipbook && out_fmt == ui::ExportFormat::Exr {
                Some(FlipbookPacker16::new(
                    cli.frames,
                    width,
                    height,
                    cli.flip_cols,
                    par.fps,
                    &preset_name,
                )?)
            } else {
                None
            };
        let mut flip_packer: Option<FlipbookPacker> =
            if cli.flipbook && out_fmt != ui::ExportFormat::Exr {
                Some(FlipbookPacker::new(
                    cli.frames,
                    width,
                    height,
                    cli.flip_cols,
                    par.fps,
                    &preset_name,
                )?)
            } else {
                None
            };
        for f in 0..cli.frames {
            // Record the pre-render state of this output frame (issue #23):
            // restores reproduce both the render and continuation exactly.
            record_cache_frame(&mut recorder, f, &engine);
            // Render/capture the state after `sim_frame` steps using
            // tracks evaluated at that same frame (issue #12).
            let eval = par.evaluated_at(engine.sim_frame as f32);
            if let Some(vdb_out) = &vdb_path {
                // VDB mode: export fields per frame (no raster render needed).
                let path = vdb_frame_path(vdb_out, f, cli.frames);
                write_vdb_from_engine(&engine, &path, &eval)?;
                if f % 20 == 0 || f + 1 == cli.frames {
                    eprintln!(
                        "vdb frame {}/{} -> {} ({:.1}s elapsed)",
                        f + 1,
                        cli.frames,
                        path.display(),
                        t0.elapsed().as_secs_f32()
                    );
                }
                let step_params = par.evaluated_at(engine.sim_frame.wrapping_add(1) as f32);
                engine.step_looped(&step_params, dt);
                continue;
            }
            if out_fmt == ui::ExportFormat::Exr {
                // Linear HDR half-float capture (issue #17).
                let half =
                    capture_exr_frame(&mut engine, &eval, &camera, width, height, steps_override)?;
                if let Some(packer) = flip_packer16.as_mut() {
                    packer.push_frame(&half)?;
                } else {
                    let path = out_dir.join(format!("frame_{f:04}.exr"));
                    exr::write_exr(&path, &half, width, height)?;
                }
            } else {
                let mut encoder =
                    engine
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("headless render"),
                        });
                engine.encode_volume(
                    &mut encoder,
                    &eval,
                    &camera,
                    &view,
                    (width, height),
                    steps_override,
                );
                engine.queue.submit([encoder.finish()]);
                let mut rgba = engine
                    .readback_rgba(&offscreen, width, height)
                    .ok_or("readback failed")?;
                if let Some((plate_rgba, pw, ph)) = &plate {
                    composite_backplate(&mut rgba, width, height, plate_rgba, *pw, *ph);
                }
                if let Some(packer) = flip_packer.as_mut() {
                    packer.push_frame(&rgba)?;
                } else {
                    let path = out_dir.join(format!("frame_{f:04}.{}", out_fmt.extension()));
                    save_frame(&path, &rgba, width, height, out_fmt)?;
                }
            }
            if f % 20 == 0 || f + 1 == cli.frames {
                eprintln!(
                    "frame {}/{} ({:.1}s elapsed)",
                    f + 1,
                    cli.frames,
                    t0.elapsed().as_secs_f32()
                );
            }
            let step_params = par.evaluated_at(engine.sim_frame.wrapping_add(1) as f32);
            engine.step_looped(&step_params, dt);
        }
        if let Some(packer) = flip_packer {
            let (total_w, total_h) = (packer.total_w(), packer.total_h());
            let (sheet_path, _sheet) = packer.finish(&out_dir)?;
            eprintln!(
                "flipbook saved: {} ({}x{} sheet)",
                sheet_path.display(),
                total_w,
                total_h
            );
        }
        if let Some(packer) = flip_packer16 {
            let (total_w, total_h) = (packer.total_w(), packer.total_h());
            let sheet_path = packer.finish(&out_dir)?;
            eprintln!(
                "flipbook saved: {} ({}x{} sheet)",
                sheet_path.display(),
                total_w,
                total_h
            );
        }
        if let Some(rec) = recorder.take() {
            let dir_disp = rec.dir.display().to_string();
            let cap = rec.cap_mb();
            let truncated = rec.manifest.truncated;
            let m = rec.finish()?;
            eprintln!(
                "cache: {} frames, {:.1} MB / cap {:.0} MB -> {}",
                m.frames.len(),
                m.total_bytes as f32 / (1024.0 * 1024.0),
                cap,
                dir_disp
            );
            if truncated {
                eprintln!("warning: cache recording stopped at the cap (--cache-max-mb)");
            }
        }
        eprintln!(
            "sequence done: {} frames in {:.1}s",
            cli.frames,
            t0.elapsed().as_secs_f32()
        );
    }
    Ok(())
}

/// Adaptive render-scale floor in absolute pixels (issue #28): the
/// auto-quality adaptor may shrink the offscreen target, but never
/// below this size on any monitor. Previously a fixed 0.30 relative
/// floor let a high-resolution (e.g. Retina) viewport decay to a
/// ~960x540 render bilinearly upscaled — softer than a 1080p display
/// that never triggered the adaptor at all.
const MIN_VIEWPORT_W: f32 = 1280.0;
const MIN_VIEWPORT_H: f32 = 720.0;

/// Lowest render scale the adaptor may reach for a physical viewport
/// of `vw`x`vh` px: the scale that yields MIN_VIEWPORT_W x
/// MIN_VIEWPORT_H, clamped to [0.30, 1.0] (small windows keep
/// steps-only adaption, as before v0.4.3).
fn adaptive_scale_floor(vw: f32, vh: f32) -> f32 {
    (MIN_VIEWPORT_W / vw.max(1.0))
        .max(MIN_VIEWPORT_H / vh.max(1.0))
        .clamp(0.30, 1.0)
}

// --------------------------------------------------------------- windowed ----

struct Runtime {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    engine: Engine,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    app: ui::AppState,
    camera: CameraRig,
    offscreen: Option<(wgpu::Texture, u32, u32)>,
    /// Backplate GPU texture + view (issue #19 phase 3), loaded
    /// lazily from `app.backplate_path` when enabled.
    backplate_tex: Option<wgpu::Texture>,
    backplate_view: Option<wgpu::TextureView>,
    /// Decoded plate pixels kept for CPU export compositing.
    backplate_image: Option<(Vec<u8>, u32, u32)>,
    backplate_loaded: Option<PathBuf>,
    backplate_failed: Option<PathBuf>,
    backplate_aspect: f32,
    last_instant: Instant,
    fps_ema: f32,
    frame_ms_ema: f32,
    effective_steps: u32,
    last_slider_steps: u32,
    /// Adaptive render scale (auto-quality may lower it below the slider,
    /// which stays the ceiling). Quadratic pixel-cost lever.
    effective_scale: f32,
    last_slider_scale: f32,
    ts_frames: u32,
    /// Raymarch steps frozen at export start (sequence matches viewport).
    export_steps: u32,
    /// Frame format frozen at export start (TGA vs PNG, issue #17).
    export_format: ui::ExportFormat,
    /// Flipbook export mode + frozen metadata (issue #21). The packer
    /// itself is created lazily on the first captured frame (tile size
    /// is only authoritative then — see capture_sequence_frame).
    export_is_flipbook: bool,
    export_total: u32,
    export_fps: f32,
    export_preset: String,
    flip_packer: Option<FlipbookPacker>,
    adapt_timer: f32,
    export_remaining: u32,
    export_dir: PathBuf,
    export_counter: u32,
    /// Optional snapshot-cache recorder for the active GUI export (issue #23).
    cache_recorder: Option<cache::CacheRecorder>,
    /// RAM ring of recently recorded snapshots (issue #23 phase 2):
    /// scrub loads hit this first, disk second.
    cache_ram: cache::RamFrameCache,
    /// Last loaded disk manifest (+ its dir), so scrub ticks do not
    /// re-read/re-verify manifest.json on every drag step.
    cache_manifest: Option<(PathBuf, cache::CacheManifest)>,
    modifiers: ModifiersState,
    cam_debug: bool,
    perf_debug: bool,
    perf_frames: u32,
    metrics_state: Option<(Instant, u64)>,
    metrics_cpu: f32,
    metrics_ram: f32,
    next_metrics: Instant,
}

impl Runtime {
    fn create(window: Arc<Window>) -> Result<Self, String> {
        let instance = gpu_instance();
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("create surface: {e}"))?;
        let (_inst, adapter, device, queue) = pollster::block_on(async {
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                    apply_limit_buckets: false,
                })
                .await
                .map_err(|e| e.to_string())?;
            let info = adapter.get_info();
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some("spectrum device"),
                    required_features: timestamp_feature(&adapter),
                    required_limits: wgpu::Limits::default(),
                    ..Default::default()
                })
                .await
                .map_err(|e| e.to_string())?;
            Ok::<_, String>(((), adapter.clone(), device, queue)).map(|x| {
                let _ = info;
                (x.0, x.1, x.2, x.3)
            })
        })?;

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                *f == wgpu::TextureFormat::Bgra8UnormSrgb
                    || *f == wgpu::TextureFormat::Rgba8UnormSrgb
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or("surface has no formats")?;
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("surface not supported by adapter")?;
        config.format = format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 2;
        surface.configure(&device, &config);

        let gpu_name = adapter.get_info().name.clone();
        let mut engine = Engine::new(device.clone(), queue.clone(), adapter.get_info());
        // IMPORTANT: render the volume into an RGBA offscreen, NOT the
        // surface format.  On many platforms the surface is BGRA; PNG
        // readback would then swap R<->B (orange flame -> blue).  The
        // blit to the surface handles any source format correctly.
        engine.set_render_format(wgpu::TextureFormat::Rgba8UnormSrgb);

        let egui_ctx = egui::Context::default();
        ui::apply_style(&egui_ctx);
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let egui_renderer =
            egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());

        let presets = params::all_presets();
        let first = presets.first().cloned();
        let (initial_params, initial_name) = match &first {
            Some(p) => (p.params.clone(), p.name.clone()),
            None => (Params::default(), "Custom".into()),
        };
        if engine.grid_res != initial_params.grid_res {
            engine.alloc_grid(initial_params.grid_res);
        }
        engine.set_noise_seed(initial_params.seed);
        let init_steps = initial_params.raymarch_steps;
        let init_domain = initial_params.domain();
        let init_scale = initial_params.resolution_scale.clamp(0.25, 2.5);
        let mut app = ui::AppState::new(initial_params, presets, initial_name);
        app.status = format!("GPU: {gpu_name}");

        Ok(Self {
            window,
            surface,
            config,
            engine,
            egui_ctx,
            egui_state,
            egui_renderer,
            app,
            camera: CameraRig::with_domain(init_domain),
            offscreen: None,
            backplate_tex: None,
            backplate_view: None,
            backplate_image: None,
            backplate_loaded: None,
            backplate_failed: None,
            backplate_aspect: 1.0,
            last_instant: Instant::now(),
            fps_ema: 60.0,
            frame_ms_ema: 16.6,
            effective_steps: init_steps,
            last_slider_steps: init_steps,
            effective_scale: init_scale,
            last_slider_scale: init_scale,
            ts_frames: 0,
            export_steps: init_steps,
            export_format: ui::ExportFormat::Png,
            export_is_flipbook: false,
            export_total: 0,
            export_fps: 60.0,
            export_preset: String::new(),
            flip_packer: None,
            adapt_timer: 0.0,
            export_remaining: 0,
            export_dir: params::user_exports_dir().join("sequence"),
            export_counter: 0,
            cache_recorder: None,
            cache_ram: cache::RamFrameCache::new(cache::DEFAULT_RAM_CACHE_MAX_MB),
            cache_manifest: None,
            modifiers: ModifiersState::default(),
            cam_debug: std::env::var_os("SPECTRUM_DEBUG_CAMERA").is_some(),
            perf_debug: std::env::var_os("SPECTRUM_DEBUG_PERF").is_some(),
            perf_frames: 0,
            metrics_state: None,
            metrics_cpu: 0.0,
            metrics_ram: 0.0,
            next_metrics: Instant::now(),
        })
    }

    fn recreate_offscreen(&mut self, w: u32, h: u32) {
        let texture = self.engine.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("volume offscreen"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Always RGBA here (see Runtime::create): PNG readback assumes
            // RGBA byte order regardless of the surface format.
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.offscreen = Some((texture, w, h));
        self.engine.invalidate_blit_cache();
    }

    fn save_preset_json(&mut self, name: &str) {
        // Bundle-aware: a Finder-launched .app saves to the per-user
        // app-support dir, not the (arbitrary/read-only) CWD.
        let dir = params::user_presets_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            self.app.status = format!("Could not create {} folder", dir.display());
            return;
        }
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = dir.join(format!("{}.json", safe.trim()));
        let preset = Preset {
            name: name.to_string(),
            description: "User preset (saved from Spectrum)".into(),
            tags: Vec::new(),
            category: String::new(),
            params: self.app.params.clone(),
        };
        let text = serde_json::to_string_pretty(&preset).unwrap_or_default();
        match std::fs::write(&path, text) {
            Ok(()) => {
                self.app.status = format!("Saved preset: {}", path.display());
                // Replace same-named entry instead of duplicating it.
                if let Some(existing) = self
                    .app
                    .presets
                    .iter_mut()
                    .find(|x| x.name.eq_ignore_ascii_case(&preset.name))
                {
                    *existing = preset;
                } else {
                    self.app.presets.push(preset);
                }
            }
            Err(e) => {
                self.app.status = format!("Save failed: {e}");
            }
        }
    }

    /// Lazily decode + upload the backplate image when enabled and
    /// the path changed (issue #19 phase 3). Failures are reported
    /// once via the status bar and not retried until the path changes.
    fn ensure_backplate_loaded(&mut self) {
        if !self.app.backplate_enabled {
            return;
        }
        let path = PathBuf::from(&self.app.backplate_path);
        if self.backplate_loaded.as_ref() == Some(&path)
            || self.backplate_failed.as_ref() == Some(&path)
        {
            return;
        }
        match load_plate_rgba(&path) {
            Ok((rgba, w, h)) => {
                let tex = self.engine.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("backplate"),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                self.engine.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex,
                        mip_level: 0,
                        origin: Default::default(),
                        aspect: Default::default(),
                    },
                    &rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w * 4),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                self.backplate_view =
                    Some(tex.create_view(&wgpu::TextureViewDescriptor::default()));
                self.backplate_tex = Some(tex);
                self.backplate_aspect = w as f32 / h.max(1) as f32;
                self.backplate_image = Some((rgba, w, h));
                self.backplate_failed = None;
                self.backplate_loaded = Some(path.clone());
                self.app.status = format!("Backplate loaded: {}", path.display());
            }
            Err(e) => {
                self.backplate_failed = Some(path);
                self.app.status = format!("Backplate failed: {e}");
            }
        }
    }

    fn capture_snapshot(&mut self) {
        let Some((tex, w, h)) = &self.offscreen else {
            return;
        };
        let (w, h) = (*w, *h);
        // EXR snapshots re-render linear HDR (the viewport offscreen
        // is already tonemapped LDR — issue #17).
        if self.app.export_format == ui::ExportFormat::Exr {
            let dir = params::user_exports_dir();
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("snapshot_{}.exr", stamp()));
            let eval = self.app.params.evaluated_at(self.engine.sim_frame as f32);
            match capture_exr_frame(
                &mut self.engine,
                &eval,
                &self.camera,
                w,
                h,
                Some(self.effective_steps),
            ) {
                Ok(half) => match exr::write_exr(&path, &half, w, h) {
                    Ok(()) => self.app.status = format!("Snapshot saved: {}", path.display()),
                    Err(e) => self.app.status = format!("Snapshot failed: {e}"),
                },
                Err(e) => self.app.status = format!("Snapshot failed: {e}"),
            }
            return;
        }
        if let Some(mut rgba) = self.engine.readback_rgba(tex, w, h) {
            // Backplate composite (issue #19): the offscreen holds
            // transparent accumulation while the plate is on.
            if self.app.backplate_enabled
                && let Some((plate_rgba, pw, ph)) = &self.backplate_image
            {
                composite_backplate(&mut rgba, w, h, plate_rgba, *pw, *ph);
            }
            let dir = params::user_exports_dir();
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!(
                "snapshot_{}.{}",
                stamp(),
                self.app.export_format.extension()
            ));
            match save_frame(&path, &rgba, w, h, self.app.export_format) {
                Ok(()) => self.app.status = format!("Snapshot saved: {}", path.display()),
                Err(e) => self.app.status = format!("Snapshot failed: {e}"),
            }
        }
    }

    /// Step the sim once with the current loop policy (issue #11).
    /// Repeat hard-resets at the bound; seamless crossfades into the
    /// saved loop-start state, which is safe during sequence export.
    fn step_and_maybe_loop(&mut self, frame_dt: f32) {
        let frame = self.engine.sim_frame.wrapping_add(1);
        let eval = self.app.params.evaluated_at(frame as f32);
        self.engine.step_looped(&eval, frame_dt);
    }

    fn redraw(&mut self) {
        let now = Instant::now();
        let dt_raw = (now - self.last_instant).as_secs_f32();
        self.last_instant = now;
        let dt = dt_raw.clamp(0.0, 0.25);
        self.fps_ema += ((1.0 / dt_raw.max(1e-4)) - self.fps_ema) * 0.08;
        self.frame_ms_ema += (dt_raw * 1000.0 - self.frame_ms_ema) * 0.08;
        self.app.push_frame_time(dt_raw);

        // Domain resize (issue #32): the world->cell mapping changed,
        // so the advected fields are meaningless — reset (textures
        // are cell counts, unchanged; no realloc) and adopt the new
        // size for camera framing/clamps. Fires on slider drag ticks
        // and preset applies (domain is a scene field, not preserved).
        let want_domain = self.app.params.domain();
        if (want_domain - self.camera.domain).abs() > 1e-6 {
            self.camera.set_domain(want_domain);
            self.engine.reset();
            self.app.status = format!("Domain resized to {want_domain:.1}; sim reset");
        }

        self.camera.update(dt.max(1e-3));
        self.engine.collect_timestamps();

        // Grid reallocation when the inspector changed the resolution.
        if self.app.params.grid_res != self.engine.grid_res {
            let g = self.app.params.grid_res;
            self.engine.alloc_grid(g);
            self.app.status = format!("Grid reallocated to {g}³ and reset");
        }

        // Noise reseed when the inspector committed a new seed: fields
        // already advected were shaped by the old curl-noise, so reset.
        if self.app.params.seed != self.engine.current_seed {
            let s = self.app.params.seed;
            self.engine.set_noise_seed(s);
            self.engine.reset();
            self.app.status = format!("Noise seed {s}; sim reset");
        }

        let sim_t0 = Instant::now();
        let should_step = self.app.playing || self.export_remaining > 0;
        if should_step {
            // During sequence export use a FIXED timestep so exported
            // frames evolve identically to headless renders (real-dt
            // stepping made exports drift from the viewport preview).
            let frame_dt = if self.export_remaining > 0 {
                self.app.params.frame_dt().clamp(0.0001, 0.25)
            } else {
                (dt * self.app.params.time_scale).clamp(0.0001, 0.066)
            };
            self.step_and_maybe_loop(frame_dt);
        }
        let sim_cpu_ms = sim_t0.elapsed().as_secs_f32() * 1000.0;

        // Adaptive quality: hold roughly 60fps by trading raymarch steps
        // first, then render scale (the quadratic pixel-cost lever — at
        // Retina resolutions scale is what actually sustains frame rate
        // under sustained load). The sliders are authoritative when they
        // (or a preset) change; the adaptor only nudges the effective
        // values between checks afterwards. Frozen during sequence
        // export (steps captured at click); the scale lever is floored
        // at an absolute pixel size (see adaptive_scale_floor, #28).
        if self.export_remaining == 0 && self.app.params.raymarch_steps != self.last_slider_steps {
            self.last_slider_steps = self.app.params.raymarch_steps;
            self.effective_steps = self.app.params.raymarch_steps;
        }
        if self.export_remaining == 0 && self.app.params.resolution_scale != self.last_slider_scale
        {
            self.last_slider_scale = self.app.params.resolution_scale;
            self.effective_scale = self.last_slider_scale.clamp(0.25, 2.5);
        }
        self.adapt_timer += dt;
        // Issue #28: bound the scale lever by absolute pixels (last
        // frame's physical viewport), not a fixed relative floor, so
        // the resting render size is the same on every monitor.
        let vp_ppp = self.window.scale_factor() as f32;
        let vp_rect = self.app.viewport_rect;
        let scale_floor = adaptive_scale_floor(
            (vp_rect.width() * vp_ppp).max(1.0),
            (vp_rect.height() * vp_ppp).max(1.0),
        );
        if self.export_remaining == 0 && self.app.params.auto_quality && self.adapt_timer > 0.5 {
            self.adapt_timer = 0.0;
            if self.frame_ms_ema > 20.0 {
                if self.effective_steps > 48 {
                    self.effective_steps = ((self.effective_steps as f32 * 0.7) as u32).max(48);
                } else if self.effective_scale > scale_floor {
                    self.effective_scale = (self.effective_scale * 0.85).max(scale_floor);
                }
            } else if self.frame_ms_ema < 17.5 {
                if self.effective_steps < self.app.params.raymarch_steps {
                    self.effective_steps =
                        (self.effective_steps + 16).min(self.app.params.raymarch_steps);
                } else if self.effective_scale < self.last_slider_scale.clamp(0.25, 2.5) {
                    self.effective_scale =
                        (self.effective_scale * 1.12).min(self.last_slider_scale.clamp(0.25, 2.5));
                }
            }
        } else if self.export_remaining == 0 && !self.app.params.auto_quality {
            self.effective_steps = self.app.params.raymarch_steps;
            self.effective_scale = self.last_slider_scale.clamp(0.25, 2.5);
        }
        if self.effective_steps > self.app.params.raymarch_steps.max(16) {
            self.effective_steps = self.app.params.raymarch_steps;
        }
        if self.perf_debug {
            self.perf_frames += 1;
            if self.perf_frames >= 60 {
                self.perf_frames = 0;
                let (gs, gr) = self.engine.gpu_times.unwrap_or((-1.0, -1.0));
                let win = self.window.inner_size();
                eprintln!(
                    "[perf] fps={:.1} frame_ms={:.2} sim_cpu_ms={:.2} gpu_sim_ms={gs:.2} gpu_render_ms={gr:.2} steps={} scale={:.2} grid={} win={}x{}",
                    self.fps_ema,
                    self.frame_ms_ema,
                    sim_cpu_ms,
                    self.effective_steps,
                    self.effective_scale,
                    self.engine.grid_res,
                    win.width,
                    win.height
                );
            }
        }

        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }

        // --- egui frame (uses last frame's viewport rect for the 3D view) ---
        let raw_input = self.egui_state.take_egui_input(&self.window);
        let perf = ui::PerfInfo {
            fps: self.fps_ema,
            frame_ms: self.frame_ms_ema,
            sim_cpu_ms,
            effective_steps: self.effective_steps,
            effective_scale: self.effective_scale,
            auto_quality_active: self.app.params.auto_quality
                && (self.effective_steps < self.app.params.raymarch_steps
                    || self.effective_scale < self.last_slider_scale.clamp(0.25, 2.5)),
            gpu_name: self.engine.adapter_info.name.clone(),
            grid_res: self.engine.grid_res,
            sim_time: self.engine.sim_time,
            sim_frame: self.engine.sim_frame,
            gpu_sim_ms: self.engine.gpu_times.map(|t| t.0),
            gpu_render_ms: self.engine.gpu_times.map(|t| t.1),
            cpu_percent: self.metrics_cpu,
            ram_mb: self.metrics_ram,
            vram_mb_est: vram_estimate_mb(self.engine.grid_res, self.engine.color_allocated()),
        };
        self.app.cache_ram_info = format!(
            "RAM ring: {} frames · {:.1} / {:.0} MB",
            self.cache_ram.len(),
            self.cache_ram.total_mb(),
            self.cache_ram.max_mb()
        );
        let (output, clipped, mut textures_delta) = {
            let out = self.egui_ctx.run_ui(raw_input, |ui| {
                ui::draw(ui, &mut self.app, &perf, &mut self.camera);
            });
            (out.platform_output, out.shapes, out.textures_delta)
        };
        self.egui_state.handle_platform_output(&self.window, output);
        let ppp_now = self.window.scale_factor() as f32;
        let clipped_primitives = self.egui_ctx.tessellate(clipped, ppp_now);

        // Consume one-shot UI flags (reset/step/camera/save/export-request).
        if self.app.want_reset || self.app.pending_reset {
            self.engine.reset();
            self.app.want_reset = false;
            self.app.pending_reset = false;
        }
        if self.app.want_frame_camera {
            self.camera.frame_domain();
            self.app.want_frame_camera = false;
        }
        if self.app.want_step {
            self.app.want_step = false;
            let sdt = self.app.params.frame_dt().clamp(0.0001, 0.25);
            self.step_and_maybe_loop(sdt);
        }
        if self.app.want_screenshot {
            // Render the snapshot frame at the slider scale, not an
            // adaptor-decayed one (issue #28; flag consumed after submit).
            self.effective_scale = self.last_slider_scale.clamp(0.25, 2.5);
        }
        if let Some(name) = self.app.want_save.take() {
            self.save_preset_json(&name);
        }
        if self.app.want_export || self.app.want_export_flipbook {
            let flipbook = self.app.want_export_flipbook;
            self.app.want_export = false;
            self.app.want_export_flipbook = false;
            // Per-render subfolder (sequence_YYYY-MM-DD_HHmmss) so
            // successive exports never overwrite each other.
            self.export_dir =
                unique_render_dir(&PathBuf::from(&self.app.export_dir_name), flipbook, stamp());
            // Pre-flight cap check (#21 follow-up): estimate the padded
            // sheet from the same formula that sizes the offscreen
            // (viewport x ppp x slider scale, restored below) so an
            // over-cap flipbook fails IMMEDIATELY with an actionable
            // message instead of aborting at the first captured frame.
            let frames = self.app.sequence_frames.max(1);
            let flip_too_big: Option<u64> = if flipbook {
                let ppp = self.window.scale_factor() as f32;
                let vr = self.app.viewport_rect;
                let scale = self.last_slider_scale.clamp(0.25, 2.5);
                let ow = (((vr.width() * ppp).max(1.0) * scale) as u32).max(1);
                let oh = (((vr.height() * ppp).max(1.0) * scale) as u32).max(1);
                let cols = (frames as f32).sqrt().ceil() as u32;
                let rows = frames.div_ceil(cols.max(1)).max(1);
                (ow as u64)
                    .checked_mul(cols as u64)
                    .and_then(|w| w.checked_mul(oh as u64))
                    .and_then(|a| a.checked_mul(rows as u64))
                    .and_then(|a| a.checked_mul(4))
                    .filter(|b| *b > FLIPBOOK_CAP_BYTES)
            } else {
                None
            };
            if flipbook && self.app.export_format == ui::ExportFormat::Exr {
                // EXR flipbook sheets are headless-only for now: the
                // GUI inspector previews u8 PNG sheets (issue #17).
                self.app.status =
                    "EXR flipbook is headless-only (--flipbook --format exr); pick PNG for a GUI flipbook"
                        .into();
            } else if let Some(bytes) = flip_too_big {
                self.app.status = format!(
                    "Flipbook too large: ~{} MiB sheet (cap {} MiB) — reduce Seq. frames, window size, or resolution scale",
                    bytes / (1024 * 1024),
                    FLIPBOOK_CAP_BYTES / (1024 * 1024)
                );
            } else {
                self.export_remaining = self.app.sequence_frames.max(1);
                self.export_counter = 0;
                // Freeze steps + camera so the sequence matches the viewport
                // frame the user saw when clicking Export.
                self.export_steps = self.effective_steps;
                self.export_format = self.app.export_format;
                self.export_is_flipbook = flipbook;
                self.export_total = self.export_remaining;
                self.export_fps = {
                    let f = self.app.params.fps;
                    if f.is_finite() && f > 0.0 { f } else { 60.0 }
                };
                self.export_preset = self.app.active_preset.clone();
                self.flip_packer = None;
                // Issue #23 phase 1: optional snapshot-cache recording.
                let cache_rec = if self.app.cache_record {
                    let dir = PathBuf::from(self.app.cache_dir.clone());
                    match cache::CacheRecorder::create(
                        &dir,
                        self.engine.grid_res,
                        self.export_fps,
                        self.app.params.frame_dt().max(1e-4),
                        self.app.params.seed,
                        self.app.params.domain(),
                        self.app.cache_max_mb,
                    ) {
                        Ok(rec) => {
                            self.app.cache_count = 0;
                            self.app.cache_info = format!("recording -> {}", dir.display());
                            Some(rec)
                        }
                        Err(e) => {
                            eprintln!("cache recording disabled: {e}");
                            None
                        }
                    }
                } else {
                    None
                };
                self.cache_recorder = cache_rec;
                // Restore the slider scale for the export (issue #28):
                // offline rendering has no fps to trade, so frames must not
                // inherit whatever the adaptor had decayed to.
                self.effective_scale = self.last_slider_scale.clamp(0.25, 2.5);
                self.camera.snap();
                self.app.playing = true;
                self.app.status = if flipbook {
                    format!(
                        "Exporting flipbook: {} frames to {}…",
                        self.export_remaining,
                        self.export_dir.display()
                    )
                } else {
                    format!(
                        "Exporting {} frames to {}…",
                        self.export_remaining,
                        self.export_dir.display()
                    )
                };
                let _ = std::fs::create_dir_all(&self.export_dir);
            }
        }
        if self.app.want_export_vdb {
            self.app.want_export_vdb = false;
            let dir = params::user_exports_dir();
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("volumetric_{}.vdb", stamp()));
            let eval = self.app.params.evaluated_at(self.engine.sim_frame as f32);
            match write_vdb_from_engine(&self.engine, &path, &eval) {
                Ok(()) => {
                    self.app.status = format!("OpenVDB exported: {}", path.display());
                }
                Err(e) => {
                    self.app.status = format!("VDB export failed: {e}");
                }
            }
        }
        // Issue #20 phase 2: GUI VDB import (restores fields, resets clocks).
        if self.app.want_import_vdb {
            self.app.want_import_vdb = false;
            let path = PathBuf::from(self.app.vdb_import_path.clone());
            match vdb::read_vdb(&path) {
                Ok(file) => {
                    let g = file
                        .grids
                        .first()
                        .map(|gr| gr.dims.0)
                        .unwrap_or(self.engine.grid_res);
                    let same_dims = file.grids.iter().all(|gr| gr.dims == (g, g, g));
                    if !same_dims {
                        self.app.status =
                            "VDB import failed: grids in file have differing dimensions".into();
                    } else {
                        if self.engine.grid_res != g {
                            self.engine.alloc_grid(g);
                            self.app.params.grid_res = g;
                        }
                        match frame_snapshot_from_vdb(
                            &file,
                            g,
                            0,
                            0.0,
                            self.app.params.domain(),
                            self.app.params.vorticity,
                        ) {
                            Ok(snap) => match self.engine.restore_frame_snapshot(&snap) {
                                Ok(()) => {
                                    let vel_note =
                                        if file.grids.iter().any(|gr| gr.name == "velocity_x") {
                                            ""
                                        } else {
                                            " (no velocity grids — zero velocity)"
                                        };
                                    self.app.status = format!(
                                        "VDB imported: {} grids ({g}³{vel_note}), sim reset: {}",
                                        file.grids.len(),
                                        path.display()
                                    );
                                }
                                Err(e) => self.app.status = format!("VDB import failed: {e}"),
                            },
                            Err(e) => self.app.status = format!("VDB import failed: {e}"),
                        }
                    }
                }
                Err(e) => self.app.status = format!("VDB import failed: {e}"),
            }
        }
        // Issue #23 phases 1+2: GUI cache scrub-load. RAM ring first,
        // disk second (manifest cached across scrub ticks).
        if self.app.want_cache_load {
            self.app.want_cache_load = false;
            // Apply the editor RAM cap pref before serving loads.
            self.cache_ram.set_max_mb(self.app.cache_ram_mb);
            let idx = self.app.cache_scrub;
            let dir = PathBuf::from(self.app.cache_dir.clone());
            // Resolve (snapshot, seed/domain notes, source label).
            let mut resolved: Option<(cache::FrameSnapshot, String, String)> = None;
            if let Some(snap) = self.cache_ram.get(idx) {
                // Keep the Transport slider list in sync with the ring.
                self.app.cache_indices = self.cache_ram.indices();
                if let Some(pos) = self.app.cache_indices.iter().position(|&i| i == idx) {
                    self.app.cache_scrub_pos = pos;
                }
                resolved = Some((snap.clone(), String::new(), "RAM".to_string()));
            } else {
                let manifest_ok = match &self.cache_manifest {
                    Some((cached_dir, m)) if *cached_dir == dir => Ok(m.clone()),
                    _ => match cache::load_manifest(&dir) {
                        Ok(m) => {
                            self.cache_manifest = Some((dir.clone(), m.clone()));
                            Ok(m)
                        }
                        Err(e) => Err(e),
                    },
                };
                match manifest_ok {
                    Ok(manifest) => {
                        self.app.cache_count = manifest.frames.len() as u32;
                        self.app.cache_indices = manifest.frames.iter().map(|f| f.index).collect();
                        self.app.cache_info = format!(
                            "{} frames · {:.1} MB (cap {:.0} MB)",
                            manifest.frames.len(),
                            manifest.total_bytes as f32 / (1024.0 * 1024.0),
                            manifest.max_bytes as f32 / (1024.0 * 1024.0)
                        );
                        match cache::load_snapshot_frame(&dir, &manifest, idx) {
                            Ok(snap) => {
                                let mut notes = String::new();
                                // Seed adoption: the redraw seed check
                                // would otherwise reset() and wipe the
                                // just-loaded frame. Adopt visibly.
                                if manifest.seed != self.app.params.seed {
                                    self.engine.set_noise_seed(manifest.seed);
                                    self.app.params.seed = manifest.seed;
                                    notes.push_str(&format!(
                                        " · noise seed {} adopted from cache",
                                        manifest.seed
                                    ));
                                }
                                let want_domain = self.app.params.domain();
                                if (manifest.domain_size - want_domain).abs() > 1e-6 {
                                    notes.push_str(&format!(
                                        " · warning: cache domain {:.1} ≠ current {:.1} \
                                         (fields shown at current domain)",
                                        manifest.domain_size, want_domain
                                    ));
                                }
                                resolved = Some((snap, notes, "disk".to_string()));
                            }
                            Err(e) => self.app.status = format!("Cache load failed: {e}"),
                        }
                    }
                    Err(e) => self.app.status = format!("Cache load failed: {e}"),
                }
            }
            if let Some((snap, notes, source)) = resolved {
                if self.engine.grid_res != snap.grid_res {
                    self.engine.alloc_grid(snap.grid_res);
                    self.app.params.grid_res = snap.grid_res;
                }
                match self.engine.restore_frame_snapshot(&snap) {
                    Ok(()) => {
                        self.app.playing = false;
                        self.app.cache_loaded_index = Some(idx);
                        self.app.status = format!(
                            "Cache frame {idx} loaded from {source} \
                             (sim_frame {} t={:.2}s){notes}",
                            snap.sim_frame, snap.sim_time
                        );
                    }
                    Err(e) => self.app.status = format!("Cache load failed: {e}"),
                }
            }
        }

        // Explosion "Ignite now" (issue #35): stamp the ignition
        // frame from the live sim clock so the blast fires next step.
        if let Some(idx) = self.app.want_ignite_explosion.take() {
            let fps = if self.app.params.fps.is_finite() && self.app.params.fps > 0.0 {
                self.app.params.fps
            } else {
                60.0
            };
            if let Some(e) = self.app.params.explosions.get_mut(idx) {
                e.ignition_frame = (self.engine.sim_time.max(0.0) * fps).round() as u32 + 1;
                self.app.status = format!(
                    "Explosion {} ignites at frame {}",
                    idx + 1,
                    e.ignition_frame
                );
            }
        }

        // Upload egui textures *before* acquiring the surface frame: if the
        // surface is outdated and we return early, the font atlas delta
        // would otherwise be lost forever (permanent tofu text).
        for (id, delta) in textures_delta.set.drain() {
            for d in &delta {
                self.egui_renderer
                    .update_texture(&self.engine.device, &self.engine.queue, id, d);
            }
        }

        // --- surface frame ---
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                self.surface.configure(&self.engine.device, &self.config);
                f
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.engine.device, &self.config);
                return;
            }
            _ => return,
        };
        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        // Viewport rect in physical pixels, snapped by edges (not by
        // origin+size): min edges round, max edges floor, so the blit
        // can never spill past the inspector border at any scale
        // factor and the engine scissor truncations become exact.
        let ppp = self.window.scale_factor() as f32;
        let vr = self.app.viewport_rect;
        let vx = (vr.min.x * ppp).round().max(0.0);
        let vy = (vr.min.y * ppp).round().max(0.0);
        let vw = ((vr.max.x * ppp).floor() - vx).max(1.0);
        let vh = ((vr.max.y * ppp).floor() - vy).max(1.0);
        let scale = self.effective_scale.clamp(0.25, 2.5);
        let ow = ((vw * scale) as u32).max(1);
        let oh = ((vh * scale) as u32).max(1);
        let need_new = match &self.offscreen {
            Some((_, w, h)) => *w != ow || *h != oh,
            None => true,
        };
        if need_new {
            self.recreate_offscreen(ow, oh);
        }
        // Backplate (issue #19 phase 3): load on demand; the volume
        // renders transparent underneath it in the viewport only.
        self.ensure_backplate_loaded();
        let backplate_on = self.app.backplate_enabled && self.backplate_tex.is_some();

        let mut encoder =
            self.engine
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("frame"),
                });
        if let Some((tex, w, h)) = &self.offscreen {
            let (w, h) = (*w, *h);
            let tex_view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let mut vp_params = self.app.params.evaluated_at(self.engine.sim_frame as f32);
            if backplate_on {
                vp_params.transparent_background = true;
            }
            self.engine.encode_volume(
                &mut encoder,
                &vp_params,
                &self.camera,
                &tex_view,
                (w, h),
                Some(if self.export_remaining > 0 {
                    self.export_steps
                } else {
                    self.effective_steps
                }),
            );
            if backplate_on {
                let plate_view = self.backplate_view.as_ref().expect("loaded plate");
                let aspect = self.backplate_aspect;
                self.engine.encode_blit_plate(
                    &mut encoder,
                    &tex_view,
                    plate_view,
                    aspect,
                    &frame_view,
                    self.config.format,
                    (size.width, size.height),
                    (vx, vy, vw, vh),
                );
            } else {
                self.engine.encode_blit(
                    &mut encoder,
                    &tex_view,
                    &frame_view,
                    self.config.format,
                    (size.width, size.height),
                    (w, h),
                    (vx, vy, vw, vh),
                );
            }
        }

        // egui paint on top.
        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [size.width, size.height],
            pixels_per_point: ppp,
        };
        let user_cmds = self.egui_renderer.update_buffers(
            &self.engine.device,
            &self.engine.queue,
            &mut encoder,
            &clipped_primitives,
            &screen_desc,
        );
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame_view,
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
            self.egui_renderer.render(
                &mut pass.forget_lifetime(),
                &clipped_primitives,
                &screen_desc,
            );
        }
        for id in textures_delta.free.drain() {
            self.egui_renderer.free_texture(&id);
        }
        self.engine
            .queue
            .submit(user_cmds.into_iter().chain([encoder.finish()]));
        self.engine.queue.present(frame);
        // Resolve GPU timestamps only ~4x/s (every 15th frame): the
        // readout is display-only, and a resolve submit + map each frame
        // is a needless queue tax (notably on Metal). Async readback,
        // collected at the top of a later frame.
        self.ts_frames = self.ts_frames.wrapping_add(1);
        if self.ts_frames % 15 == 1 {
            self.engine.issue_timestamp_resolve();
        }
        if Instant::now() >= self.next_metrics {
            let (cpu, ram) = process_cpu_ram(&mut self.metrics_state);
            self.metrics_cpu = cpu;
            self.metrics_ram = ram;
            self.next_metrics = Instant::now() + Duration::from_millis(250);
        }

        // Sequence export / screenshot capture (after submit; queue
        // ordering keeps the copies after this frame's render).
        if self.app.want_screenshot {
            self.app.want_screenshot = false;
            self.capture_snapshot();
        }
        if self.export_remaining > 0 {
            self.capture_sequence_frame();
        }
        self.window.request_redraw();
    }

    /// Record the frame just saved by the GUI export into the snapshot
    /// cache (issue #23). Capture uses the jitter index the render
    /// consumed (`engine.frame_index` is already incremented by it).
    fn record_export_frame_to_cache(&mut self) {
        let Some(rec) = self.cache_recorder.as_mut() else {
            return;
        };
        if rec.stopped {
            return;
        }
        let idx = self.export_counter;
        let fi = self.engine.frame_index.wrapping_sub(1);
        match rec.record(&self.engine, idx, Some(fi)) {
            Ok(true) => {
                // Feed the RAM ring (issue #23 phase 2) from the
                // recorder's captured snapshot — no second readback.
                if let Some(snap) = rec.last_snapshot.clone() {
                    self.cache_ram.insert(idx, snap);
                }
            }
            Ok(false) => {
                self.app.cache_info = format!(
                    "recording stopped at cap {:.0} MB (frame {idx})",
                    rec.cap_mb()
                );
            }
            Err(e) => {
                eprintln!("cache record failed at frame {idx}: {e}; recording stopped");
                rec.stopped = true;
            }
        }
    }

    /// Finish the active GUI cache recording (if any), updating the
    /// panel info and appending the cache summary to `base_status`.
    fn finish_cache_recording(&mut self, base_status: String) -> String {
        let Some(rec) = self.cache_recorder.take() else {
            return base_status;
        };
        let dir_disp = rec.dir.display().to_string();
        let dir_path = rec.dir.clone();
        let cap = rec.cap_mb();
        let truncated = rec.manifest.truncated;
        match rec.finish() {
            Ok(m) => {
                let info = format!(
                    "{} frames · {:.1} MB (cap {:.0} MB)",
                    m.frames.len(),
                    m.total_bytes as f32 / (1024.0 * 1024.0),
                    cap
                );
                self.app.cache_count = m.frames.len() as u32;
                self.app.cache_info = info.clone();
                // Timeline scrubber source list (issue #23 phase 2):
                // sparse-manifest-safe indices in recorded order.
                self.app.cache_indices = m.frames.iter().map(|f| f.index).collect();
                self.cache_manifest = Some((dir_path, m));
                format!(
                    "{base_status} · cache: {info} -> {dir_disp}{}",
                    if truncated { " (cap reached)" } else { "" }
                )
            }
            Err(e) => format!("{base_status} · cache manifest error: {e}"),
        }
    }

    fn capture_sequence_frame(&mut self) {
        if self.export_remaining == 0 {
            return;
        }
        let Some((tex, w, h)) = &self.offscreen else {
            return;
        };
        let (w, h) = (*w, *h);
        let _ = std::fs::create_dir_all(&self.export_dir);
        // EXR sequence frames re-render linear HDR per frame (issue
        // #17; GUI flipbook+EXR is rejected at export start).
        if self.export_format == ui::ExportFormat::Exr && !self.export_is_flipbook {
            let path = self
                .export_dir
                .join(format!("frame_{:04}.exr", self.export_counter));
            let eval = self.app.params.evaluated_at(self.engine.sim_frame as f32);
            let saved = capture_exr_frame(
                &mut self.engine,
                &eval,
                &self.camera,
                w,
                h,
                Some(self.export_steps),
            )
            .and_then(|half| exr::write_exr(&path, &half, w, h));
            match saved {
                Ok(()) => {
                    self.record_export_frame_to_cache();
                    self.export_counter += 1;
                    self.export_remaining -= 1;
                    if self.export_remaining == 0 {
                        let base = format!("Sequence exported to {}", self.export_dir.display());
                        self.app.status = self.finish_cache_recording(base);
                    } else {
                        self.app.status =
                            format!("Exporting… {} frames left", self.export_remaining);
                    }
                }
                Err(e) => {
                    self.export_remaining = 0;
                    let base = format!("EXR export failed: {e}");
                    self.app.status = self.finish_cache_recording(base);
                }
            }
            self.last_instant = Instant::now();
            return;
        }
        if let Some(mut rgba) = self.engine.readback_rgba(tex, w, h) {
            // Backplate composite (issue #19) before pack/save.
            if self.app.backplate_enabled
                && let Some((plate_rgba, pw, ph)) = &self.backplate_image
            {
                composite_backplate(&mut rgba, w, h, plate_rgba, *pw, *ph);
            }
            // Flipbook mode: tile into the packer instead of saving
            // per-frame files (sheet itself always PNG, like headless).
            // The packer is created lazily here: tile dims are only
            // authoritative from this first readback (the export-start
            // scale restore above can still change offscreen size).
            let flip_ok: Option<Result<(), String>> = if self.export_is_flipbook {
                if self.flip_packer.is_none() {
                    match FlipbookPacker::new(
                        self.export_total,
                        w,
                        h,
                        None,
                        self.export_fps,
                        &self.export_preset.clone(),
                    ) {
                        Ok(p) => self.flip_packer = Some(p),
                        Err(e) => {
                            self.export_remaining = 0;
                            self.export_is_flipbook = false;
                            let base = format!("Flipbook export failed: {e}");
                            self.app.status = self.finish_cache_recording(base);
                            self.last_instant = Instant::now();
                            return;
                        }
                    }
                }
                Some(self.flip_packer.as_mut().unwrap().push_frame(&rgba))
            } else {
                None
            };
            let saved_ok = match &flip_ok {
                Some(r) => r.is_ok(),
                None => {
                    let path = self.export_dir.join(format!(
                        "frame_{:04}.{}",
                        self.export_counter,
                        self.export_format.extension()
                    ));
                    save_frame(&path, &rgba, w, h, self.export_format).is_ok()
                }
            };
            if saved_ok {
                self.record_export_frame_to_cache();
                self.export_counter += 1;
                self.export_remaining -= 1;
                if self.export_remaining == 0 {
                    if self.export_is_flipbook {
                        self.finish_flipbook_export();
                    } else {
                        self.app.status =
                            format!("Sequence exported to {}", self.export_dir.display());
                    }
                    let base = self.app.status.clone();
                    self.app.status = self.finish_cache_recording(base);
                } else if self.export_is_flipbook {
                    self.app.status =
                        format!("Exporting flipbook… {} frames left", self.export_remaining);
                } else {
                    self.app.status = format!("Exporting… {} frames left", self.export_remaining);
                }
            } else {
                self.export_remaining = 0;
                self.export_is_flipbook = false;
                self.flip_packer = None;
                let base = if self.export_is_flipbook {
                    match &flip_ok {
                        Some(Err(e)) => format!("Flipbook export failed: {e}"),
                        _ => "Flipbook export failed (write error)".into(),
                    }
                } else {
                    "Export failed (write error)".to_string()
                };
                self.app.status = self.finish_cache_recording(base);
            }
        }
        // The blocking readback stall must not leak into the next frame's dt.
        self.last_instant = Instant::now();
    }

    /// Finish a GUI flipbook export: write flipbook.png/.json via the
    /// packer, then hand the sheet to the inspector preview (issue #21).
    fn finish_flipbook_export(&mut self) {
        self.export_is_flipbook = false;
        let Some(packer) = self.flip_packer.take() else {
            self.app.status = format!("Sequence exported to {}", self.export_dir.display());
            return;
        };
        let meta = (
            packer.cols,
            packer.frame_w,
            packer.frame_h,
            packer.frames_total,
            packer.fps,
            packer.total_w(),
            packer.total_h(),
        );
        let dir = self.export_dir.clone();
        match packer.finish(&dir) {
            Ok((path, sheet)) => {
                self.app.flip_sheet = Some(crate::ui::FlipbookSheet {
                    rgba: sheet,
                    total_w: meta.5,
                    cols: meta.0,
                    frame_w: meta.1,
                    frame_h: meta.2,
                    frames: meta.3,
                    fps: meta.4,
                });
                self.app.flip_frame = 0;
                self.app.flip_playing = false;
                self.app.flip_accum = 0.0;
                self.app.flip_shown_frame = None;
                self.app.status = format!("Flipbook exported: {}", path.display());
            }
            Err(e) => {
                self.app.status = format!("Flipbook export failed: {e}");
            }
        }
    }

    /// Wheel/pinch zoom, always centred on the current orbit target
    /// (Blender default). The old zoom-to-cursor checkbox was removed
    /// in issue #34: its toggle never actually changed the behaviour.
    fn wheel_zoom(&mut self, factor: f32) {
        self.camera.zoom(factor);
    }

    fn cursor_in_viewport(&self, x: f32, y: f32) -> bool {
        let ppp = self.window.scale_factor() as f32;
        let vr = self.app.viewport_rect;
        x >= vr.min.x * ppp && x <= vr.max.x * ppp && y >= vr.min.y * ppp && y <= vr.max.y * ppp
    }
}

// The draw pass returns UiActions; redraw() consumes them through this
// thread-local-free approach: we wrap ui::draw's return by storing it on
// the runtime during the egui run (see AppState flags below).

struct App {
    runtime: Option<Runtime>,
    init_error: Option<String>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.runtime.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Spectrum — Volumetric Flames & Smoke")
            .with_inner_size(Size::new(winit::dpi::LogicalSize::new(1280, 800)))
            .with_min_inner_size(Size::new(winit::dpi::LogicalSize::new(880, 560)))
            .with_maximized(true);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };
        match Runtime::create(window) {
            Ok(rt) => {
                rt.window.request_redraw();
                self.runtime = Some(rt);
            }
            Err(e) => {
                eprintln!("Spectrum failed to start: {e}");
                self.init_error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(rt) = &mut self.runtime else { return };

        // Camera input first (raw winit events, viewport-gated).
        match &event {
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = (position.x as f32, position.y as f32);
                let (lx, ly) = rt.app.last_cursor;
                let dx = x - lx;
                let dy = y - ly;
                rt.app.last_cursor = (x, y);
                rt.app.cursor_phys = (x, y);
                if let Some(kind) = rt.app.dragging {
                    match kind {
                        ui::DragKind::Orbit => rt.camera.orbit(dx, dy),
                        ui::DragKind::Pan => rt.camera.pan(dx, dy),
                        ui::DragKind::Dolly => rt.camera.zoom((dy * 0.005).exp()),
                    }
                    if rt.cam_debug {
                        let g = &rt.camera.goal;
                        eprintln!(
                            "[cam] drag={kind:?} dx={dx:.0} dy={dy:.0} -> yaw={:.2} pitch={:.2} dist={:.2} target={:?}",
                            g.yaw, g.pitch, g.dist, g.target
                        );
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (x, y) = rt.app.cursor_phys;
                if *state == ElementState::Pressed && rt.cursor_in_viewport(x, y) {
                    // Blender navigation only: middle-drag orbits,
                    // Shift+middle pans (in the drag direction), Ctrl+middle
                    // dollies.  The left mouse button never moves the camera
                    // (Blender reserves it for tools/selection); right-drag
                    // pan is kept as a convenience for mice without a wheel
                    // click.
                    let kind = match button {
                        MouseButton::Middle if rt.modifiers.control_key() => {
                            Some(ui::DragKind::Dolly)
                        }
                        MouseButton::Middle if rt.modifiers.shift_key() => Some(ui::DragKind::Pan),
                        MouseButton::Middle => Some(ui::DragKind::Orbit),
                        MouseButton::Right => Some(ui::DragKind::Pan),
                        _ => None,
                    };
                    rt.app.dragging = kind;
                } else if *state == ElementState::Released {
                    rt.app.dragging = None;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = rt.app.cursor_phys;
                if rt.cursor_in_viewport(x, y) {
                    match delta {
                        // Physical mouse wheel notches: zoom (center).
                        MouseScrollDelta::LineDelta(_, dy) => {
                            rt.wheel_zoom((-dy * 0.12).exp());
                        }
                        // Trackpad two-finger drag (PixelDelta): orbit,
                        // or pan while Shift is held (issue #2).
                        MouseScrollDelta::PixelDelta(p) => {
                            if rt.modifiers.shift_key() {
                                rt.camera.pan(p.x as f32, p.y as f32);
                            } else {
                                rt.camera.orbit(p.x as f32, p.y as f32);
                            }
                            if rt.cam_debug {
                                eprintln!(
                                    "[cam] trackpad/two-finger dx={:.1} dy={:.1} shift={}",
                                    p.x,
                                    p.y,
                                    rt.modifiers.shift_key()
                                );
                            }
                        }
                    }
                }
            }
            WindowEvent::PinchGesture { delta, .. } => {
                // macOS trackpad pinch: positive delta = magnify (zoom in).
                let f = (-(*delta).clamp(-0.5, 0.5) * 2.0).exp().clamp(0.5, 2.0) as f32;
                rt.wheel_zoom(f);
            }
            WindowEvent::KeyboardInput { event: key, .. } => {
                // Blender numpad navigation.  Ignored while typing in a
                // text field (egui_wants state from the previous frame).
                if key.state == ElementState::Pressed && !rt.egui_ctx.egui_wants_keyboard_input() {
                    use winit::keyboard::{KeyCode, PhysicalKey};
                    if let PhysicalKey::Code(code) = key.physical_key {
                        match code {
                            KeyCode::Numpad1 if !key.repeat => rt.camera.view_front(),
                            KeyCode::Numpad3 if !key.repeat => rt.camera.view_right(),
                            KeyCode::Numpad7 if !key.repeat => rt.camera.view_top(),
                            KeyCode::Numpad9 if !key.repeat => rt.camera.view_opposite(),
                            KeyCode::Numpad5 if !key.repeat => rt.camera.toggle_ortho(),
                            KeyCode::NumpadDecimal | KeyCode::Home if !key.repeat => {
                                rt.camera.frame_domain()
                            }
                            KeyCode::Numpad4 => rt.camera.orbit(-70.0, 0.0),
                            KeyCode::Numpad6 => rt.camera.orbit(70.0, 0.0),
                            KeyCode::Numpad2 => rt.camera.orbit(0.0, 70.0),
                            KeyCode::Numpad8 => rt.camera.orbit(0.0, -70.0),
                            _ => {}
                        }
                    }
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                rt.modifiers = m.state();
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    rt.config.width = size.width;
                    rt.config.height = size.height;
                    rt.surface.configure(&rt.engine.device, &rt.config);
                    rt.offscreen = None;
                }
            }
            // Moving the window between differently-scaled monitors
            // (issue #28, H4): reconfigure the surface at the new
            // physical size and force offscreen recreation, like Resized.
            WindowEvent::ScaleFactorChanged { .. } => {
                let inner_size = rt.window.inner_size();
                if inner_size.width > 0 && inner_size.height > 0 {
                    rt.config.width = inner_size.width;
                    rt.config.height = inner_size.height;
                    rt.surface.configure(&rt.engine.device, &rt.config);
                    rt.offscreen = None;
                }
            }
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            _ => {}
        }

        let _response = rt.egui_state.on_window_event(&rt.window, &event);
        if matches!(event, WindowEvent::RedrawRequested) {
            rt.redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(rt) = &mut self.runtime {
            // Frame pacing: cap production at ~60fps. On 120Hz displays
            // AutoVsync would otherwise let the app chase 120fps, drawing
            // ~2x power for motion the sim doesn't need — under sustained
            // load that heats/throttles the GPU and ends up far below 60.
            let deadline = rt.last_instant + Duration::from_secs_f32(1.0 / 60.0);
            let now = Instant::now();
            if now < deadline {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
            } else {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
                rt.window.request_redraw();
            }
        }
    }
}

fn run_windowed() -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let mut app = App {
        runtime: None,
        init_error: None,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    if let Some(e) = &app.init_error {
        return Err(e.clone());
    }
    Ok(())
}

fn main() {
    let cli = match parse_cli() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    if let Some(dir) = &cli.dump_thumbs {
        match dump_thumbs(dir) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("thumbnail generation failed: {e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(name) = &cli.dump_preset {
        // Prefer the built-in definition so `--dump-preset` can refresh a
        // shipped preset file even when a same-named user file overrides it.
        let builtins = params::builtin_presets();
        let lower = name.to_lowercase();
        // `--dump-preset all`: materialize every built-in (issue #26
        // library). --dump-out, if given, is the target DIRECTORY.
        if lower == "all" {
            let dir = cli
                .dump_out
                .clone()
                .unwrap_or_else(|| PathBuf::from("presets"));
            let mut failed = false;
            for p in &builtins {
                let out = dir.join(format!("{}.json", p.name.replace(' ', "_")));
                let text = serde_json::to_string_pretty(p).unwrap_or_default();
                match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&out, text)) {
                    Ok(()) => println!("preset '{}' written to {}", p.name, out.display()),
                    Err(e) => {
                        eprintln!("failed to write preset {}: {e}", out.display());
                        failed = true;
                    }
                }
            }
            std::process::exit(if failed { 1 } else { 0 });
        }
        // Clone the WHOLE preset so metadata (tags/category) survives the dump.
        let preset: Preset = if let Some(p) = builtins
            .iter()
            .find(|p| p.name.to_lowercase() == lower || p.name.to_lowercase().contains(&lower))
        {
            p.clone()
        } else {
            let merged = params::all_presets();
            if let Some(p) = merged
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name.as_str()))
            {
                p.clone()
            } else {
                let (par, label) = load_preset_params(Some(name), &merged);
                let found = merged.iter().find(|p| p.name.eq_ignore_ascii_case(&label));
                Preset {
                    name: label.clone(),
                    description: found
                        .map(|p| p.description.clone())
                        .unwrap_or_else(|| format!("Dumped preset: {label}")),
                    tags: found.map(|p| p.tags.clone()).unwrap_or_default(),
                    category: found.map(|p| p.category.clone()).unwrap_or_default(),
                    params: par,
                }
            }
        };
        let label = preset.name.clone();
        let out = cli.dump_out.clone().unwrap_or_else(|| {
            PathBuf::from("presets").join(format!("{}.json", label.replace(' ', "_")))
        });
        let text = serde_json::to_string_pretty(&preset).unwrap_or_default();
        match std::fs::create_dir_all(out.parent().unwrap_or(Path::new(".")))
            .and_then(|()| std::fs::write(&out, text))
        {
            Ok(()) => {
                println!("preset '{label}' written to {}", out.display());
                return;
            }
            Err(e) => {
                eprintln!("failed to write preset: {e}");
                std::process::exit(1);
            }
        }
    }
    let result = if cli.headless {
        run_headless(cli)
    } else {
        run_windowed()
    };
    if let Err(e) = result {
        eprintln!("Spectrum error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Cli, adaptive_scale_floor, apply_set_overrides, build_variations, camera_from_cli,
        composite_backplate, encode_tga, load_camera_file, parse_keyframe_spec,
        parse_path_key_spec, swizzle_velocity, variation_path,
    };
    use crate::camera::{Camera, CameraFile};
    use crate::params::Params;

    /// Issue #28: the adaptor's scale floor is an absolute pixel size,
    /// identical on every monitor.
    #[test]
    fn adaptive_scale_floor_is_absolute_pixels() {
        // Retina-class viewport: 1280/3200 = 0.40 resting floor.
        assert!((adaptive_scale_floor(3200.0, 1800.0) - 0.40).abs() < 1e-6);
        // 1080p: 1280/1920 = 2/3.
        assert!((adaptive_scale_floor(1920.0, 1080.0) - 2.0 / 3.0).abs() < 1e-6);
        // Small windows: steps-only adaption (floor clamped to 1.0).
        assert!((adaptive_scale_floor(800.0, 500.0) - 1.0).abs() < 1e-6);
        // Huge displays: never below the legacy 0.30 relative bound.
        assert!((adaptive_scale_floor(7680.0, 4320.0) - 0.30).abs() < 1e-6);
        // Zero/degenerate viewport must not divide by zero.
        assert!((adaptive_scale_floor(0.0, 0.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn set_override_applies_seed() {
        let mut p = Params::default();
        apply_set_overrides(&mut p, &["seed=42".to_string()]).expect("seed override");
        assert_eq!(p.seed, 42);
    }

    #[test]
    fn set_override_applies_fps() {
        let mut p = Params::default();
        apply_set_overrides(&mut p, &["fps=24".to_string()]).expect("fps override");
        assert!((p.fps - 24.0).abs() < 1e-6);
    }

    #[test]
    fn set_override_applies_loop_frames() {
        let mut p = Params::default();
        apply_set_overrides(&mut p, &["loop_frames=90".to_string()]).expect("loop override");
        assert_eq!(p.loop_frames, 90);
    }

    #[test]
    fn set_override_applies_loop_mode_and_blend() {
        let mut p = Params::default();
        apply_set_overrides(
            &mut p,
            &[
                "loop_mode=\"seamless\"".to_string(),
                "loop_blend_frames=6".to_string(),
            ],
        )
        .expect("loop mode override");
        assert_eq!(p.loop_mode, crate::params::LoopMode::Seamless);
        assert_eq!(p.loop_blend_frames, 6);
    }

    #[test]
    fn keyframe_and_path_specs_parse_and_reject_bad_input() {
        assert_eq!(
            parse_keyframe_spec("flame_intensity@30=4.5").unwrap(),
            ("flame_intensity".to_string(), 30, 4.5)
        );
        assert_eq!(
            parse_keyframe_spec("wind.x@0=-2").unwrap(),
            ("wind.x".to_string(), 0, -2.0)
        );
        assert!(parse_keyframe_spec("flame_intensity=4").is_err());
        assert!(parse_keyframe_spec("flame_intensity@x=4").is_err());
        assert!(parse_keyframe_spec("flame_intensity@1=NaN").is_err());

        let (e, f, p) = parse_path_key_spec("0@12=1.5,-2,3").unwrap();
        assert_eq!((e, f), (0, 12));
        assert_eq!(p, [1.5, -2.0, 3.0]);
        assert!(parse_path_key_spec("0@1=1,2").is_err());
        assert!(parse_path_key_spec("0@1=1,2,x").is_err());
        assert!(parse_path_key_spec("nope@1=1,2,3").is_err());
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)] // test pokes fields on defaults
    fn variations_are_deterministic_and_ranged() {
        // No --vary: single base clone, unchanged.
        let base = Params::default();
        let cli = Cli::default();
        let one = build_variations(&base, &cli).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].buoyancy, base.buoyancy);
        // Wedge: same seed+ranges reproduce the same batch; values
        // land inside [min,max] (post-clamp ranges are wider here).
        let mut cli = Cli::default();
        cli.seed = Some(7);
        cli.varies = vec![
            "buoyancy=4,7".to_string(),
            "smoke_density=0.6,1.4".to_string(),
        ];
        cli.variations = 4;
        let mut base2 = base.clone();
        base2.seed = 7;
        let a = build_variations(&base2, &cli).unwrap();
        let b = build_variations(&base2, &cli).unwrap();
        assert_eq!(a.len(), 4);
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.buoyancy, y.buoyancy);
            assert_eq!(x.smoke_density, y.smoke_density);
        }
        for v in &a {
            assert!((4.0..=7.0).contains(&v.buoyancy), "buoyancy {}", v.buoyancy);
            assert!(
                (0.6..=1.4).contains(&v.smoke_density),
                "smoke_density {}",
                v.smoke_density
            );
        }
        // Distinct variations actually differ somewhere.
        assert!(a.windows(2).any(|w| w[0].buoyancy != w[1].buoyancy));
        // A different base seed gives a different batch.
        let mut base3 = base.clone();
        base3.seed = 8;
        let c = build_variations(&base3, &cli).unwrap();
        assert!(a.iter().zip(&c).any(|(x, y)| x.buoyancy != y.buoyancy));
        // Validation: unknown field, inverted range, malformed spec.
        let mut bad = cli.clone();
        bad.varies = vec!["wind=0,1".to_string()];
        assert!(build_variations(&base2, &bad).is_err());
        bad.varies = vec!["buoyancy=7,4".to_string()];
        assert!(build_variations(&base2, &bad).is_err());
        bad.varies = vec!["buoyancy".to_string()];
        assert!(build_variations(&base2, &bad).is_err());
    }

    #[test]
    fn variation_path_expansion_rules() {
        use std::path::Path;
        // Token replacement (dir and mid-path).
        assert_eq!(
            variation_path(Path::new("wedge/$(variation)"), 2, true),
            Path::new("wedge/var02")
        );
        assert_eq!(
            variation_path(Path::new("wedge/$(variation)/seq"), 0, true),
            Path::new("wedge/var00/seq")
        );
        // No token + multi: dirs gain varNN, files gain _varNN stem.
        assert_eq!(
            variation_path(Path::new("exports/seq"), 1, true),
            Path::new("exports/seq/var01")
        );
        assert_eq!(
            variation_path(Path::new("exports/shot.png"), 3, true),
            Path::new("exports/shot_var03.png")
        );
        // Single: untouched even with a token? Token still expands
        // (index 0) — documented behavior for explicit tokens.
        assert_eq!(
            variation_path(Path::new("exports/seq"), 0, false),
            Path::new("exports/seq")
        );
    }

    #[test]
    fn backplate_composite_letterboxes_and_respects_alpha() {
        // Plate 2x2: red, green / blue, white. Frame 4x2, all alpha 0
        // (fully transparent volume) -> output is the letterboxed
        // plate: scale 1, centred with ox=1; x=0 and x=3 clamp edges.
        let plate: Vec<u8> = vec![
            255, 0, 0, 255, 0, 255, 0, 255, // row0 red, green
            0, 0, 255, 255, 255, 255, 255, 255, // row1 blue, white
        ];
        let mut rgba = vec![0u8; 4 * 2 * 4];
        composite_backplate(&mut rgba, 4, 2, &plate, 2, 2);
        let px = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * 4 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };
        assert_eq!(px(0, 0), [255, 0, 0, 255], "left edge clamps to red");
        assert_eq!(px(1, 0), [255, 0, 0, 255], "x=1 -> plate px0 red");
        assert_eq!(px(2, 0), [0, 255, 0, 255], "x=2 -> plate px1 green");
        assert_eq!(px(3, 1), [255, 255, 255, 255], "right edge white");
        assert_eq!(px(1, 1), [0, 0, 255, 255], "blue");
        // Opaque volume pixel (alpha 255) is untouched by the plate.
        let mut rgba2 = vec![10u8, 20, 30, 255];
        composite_backplate(&mut rgba2, 1, 1, &plate, 2, 2);
        assert_eq!(rgba2, vec![10, 20, 30, 255]);
        // Half-covered pixel blends straight over.
        let mut rgba3 = vec![0u8, 0, 0, 128];
        composite_backplate(&mut rgba3, 1, 1, &plate, 2, 2);
        assert_eq!(rgba3[3], 255, "composite is opaque");
        // 1x1 target samples the plate centre (bilinear sRGB grey
        // 0.5 -> linear 0.214) at coverage 1-128/255 ~= 0.498 ->
        // linear 0.107 -> sRGB ~0.36 -> ~92 per channel.
        assert!(
            (85..=100).contains(&rgba3[0]) && rgba3[0] == rgba3[1] && rgba3[1] == rgba3[2],
            "centre grey blend: {rgba3:?}"
        );
    }

    #[test]
    fn velocity_swizzle_matches_axis_presets() {
        // Pure up-draught in sim space (vy dominant, as in a plume):
        // Blender Z-up file must show it as +velocity_z with ~no y;
        // Y-up keeps it as +velocity_y. Sign of z flips into file y.
        assert_eq!(swizzle_velocity(0.0, 3.0, 0.0, false), (0.0, 0.0, 3.0));
        assert_eq!(swizzle_velocity(0.0, 3.0, 0.0, true), (0.0, 3.0, 0.0));
        assert_eq!(swizzle_velocity(1.0, 2.0, 3.0, false), (1.0, -3.0, 2.0));
        assert_eq!(swizzle_velocity(1.0, 2.0, 3.0, true), (1.0, 2.0, 3.0));
    }

    #[test]
    fn tga_encoding_swaps_rb_and_sets_header() {
        // 2x2 RGBA with distinct channels per pixel.
        let rgba: [u8; 16] = [
            255, 0, 0, 255, //
            0, 255, 0, 128, //
            0, 0, 255, 255, //
            10, 20, 30, 40,
        ];
        let out = encode_tga(&rgba, 2, 2).expect("tga encode");
        assert_eq!(out.len(), 18 + 16);
        assert_eq!(out[0], 0, "id length");
        assert_eq!(out[1], 0, "color map type");
        assert_eq!(out[2], 2, "uncompressed truecolor");
        assert_eq!(u16::from_le_bytes([out[12], out[13]]), 2, "width");
        assert_eq!(u16::from_le_bytes([out[14], out[15]]), 2, "height");
        assert_eq!(out[16], 32, "bits per pixel");
        assert_eq!(out[17], 0x28, "8 alpha bits | top-origin");
        // Payload is BGRA (R<->B swapped), top row first.
        assert_eq!(&out[18..22], &[0, 0, 255, 255]);
        assert_eq!(&out[22..26], &[0, 255, 0, 128]);
        assert_eq!(&out[26..30], &[255, 0, 0, 255]);
        assert_eq!(&out[30..34], &[30, 20, 10, 40]);
    }

    #[test]
    fn tga_rejects_bad_sizes() {
        assert!(encode_tga(&[0; 4], 0, 1).is_err());
        assert!(encode_tga(&[0; 4], 2, 2).is_err(), "length mismatch");
        assert!(encode_tga(&[], 65536, 1).is_err());
    }

    #[test]
    fn set_override_applies_forces() {
        let mut p = Params::default();
        apply_set_overrides(
            &mut p,
            &["forces=[{\"type\":\"vortex\",\"enabled\":true,\"position\":[4,2.5,4],\"radius\":1.5,\"strength\":10,\"axis\":[0,1,0]}]".to_string()],
        )
        .expect("forces override");
        assert_eq!(p.forces.len(), 1);
        assert_eq!(p.forces[0].kind, crate::params::ForceKind::Vortex);
    }

    #[test]
    fn set_override_applies_colliders() {
        let mut p = Params::default();
        apply_set_overrides(
            &mut p,
            &["colliders=[{\"type\":\"sphere\",\"enabled\":true,\"position\":[4,3.2,4],\"radius\":1.15,\"friction\":0.5,\"subtract_smoke\":true,\"subtract_flame\":true}]".to_string()],
        )
        .expect("colliders override");
        assert_eq!(p.colliders.len(), 1);
        assert_eq!(p.colliders[0].kind, crate::params::ColliderKind::Sphere);
        assert!(p.colliders[0].subtract_smoke);
        assert!(p.colliders[0].subtract_flame);
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)] // test pokes fields on a default
    fn load_preset_params_reads_full_preset_and_bare_files() {
        use super::load_preset_params;
        let dir =
            std::env::temp_dir().join(format!("spectrum-preset-test-{}-load", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let merged = crate::params::all_presets();

        // Full Preset object (the shipped-file shape) must load its
        // params, not fall back to defaults (issue #26 bug fix).
        let mut full = crate::params::builtin_presets()[0].clone();
        full.params.buoyancy = 9.25;
        let full_path = dir.join("full.json");
        std::fs::write(&full_path, serde_json::to_string_pretty(&full).unwrap()).unwrap();
        let (params, label) = load_preset_params(Some(full_path.to_str().unwrap()), &merged);
        assert_eq!(label, full.name);
        assert!((params.buoyancy - 9.25).abs() < 1e-6);

        // Bare Params object still loads (label = path).
        let mut bare = Params::default();
        bare.buoyancy = 7.5;
        let bare_path = dir.join("bare.json");
        std::fs::write(&bare_path, bare.to_json()).unwrap();
        let (params2, label2) = load_preset_params(Some(bare_path.to_str().unwrap()), &merged);
        assert_eq!(label2, bare_path.to_str().unwrap());
        assert!((params2.buoyancy - 7.5).abs() < 1e-6);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn camera_from_cli_default_is_camera_default() {
        let rig = camera_from_cli(&Cli::default(), None, crate::params::DOMAIN_SIZE);
        assert_eq!(rig.goal.yaw, Camera::default().yaw);
        assert_eq!(rig.goal.pitch, Camera::default().pitch);
        assert_eq!(rig.goal.dist, Camera::default().dist);
        assert_eq!(rig.current.yaw, rig.goal.yaw, "headless rig is snapped");
        assert!(!rig.ortho);
    }

    #[test]
    fn camera_from_cli_default_frames_the_given_domain() {
        // Issue #32: headless default framing follows the preset domain.
        let rig = camera_from_cli(&Cli::default(), None, 16.0);
        assert_eq!(rig.domain, 16.0);
        assert_eq!(rig.goal.target, [8.0, 16.0 * 0.42, 8.0]);
        assert!((rig.goal.dist - 16.0 * 1.38).abs() < 1e-5);
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)] // test pokes fields on a default Cli
    fn camera_from_cli_file_then_cli_precedence() {
        let file = CameraFile {
            version: 1,
            target: Some([3.0, 2.0, 5.0]),
            azimuth_deg: Some(80.0),
            elevation_deg: Some(30.0),
            distance: Some(9.0),
            eye: None,
            fov_deg: Some(35.0),
            ortho: true,
        };
        let rig = camera_from_cli(&Cli::default(), Some(&file), crate::params::DOMAIN_SIZE);
        assert!((rig.goal.yaw - 80f32.to_radians()).abs() < 1e-6);
        assert!((rig.goal.pitch - 30f32.to_radians()).abs() < 1e-6);
        assert_eq!(rig.goal.dist, 9.0);
        assert_eq!(rig.goal.target, [3.0, 2.0, 5.0]);
        assert!(rig.ortho);

        // Explicit CLI azimuth wins; other file fields survive.
        let mut cli = Cli::default();
        cli.azimuth_deg = Some(10.0);
        let rig2 = camera_from_cli(&cli, Some(&file), crate::params::DOMAIN_SIZE);
        assert!((rig2.goal.yaw - 10f32.to_radians()).abs() < 1e-6);
        assert!((rig2.goal.pitch - 30f32.to_radians()).abs() < 1e-6);
        assert_eq!(rig2.goal.dist, 9.0);
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn camera_file_load_errors_are_hard() {
        let mut cli = Cli::default();
        cli.camera = Some(std::path::PathBuf::from(
            "/nonexistent/definitely-missing-camera.json",
        ));
        assert!(load_camera_file(&cli).is_err());
        let dir = std::env::temp_dir().join(format!("spectrum-cam-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.json");
        std::fs::write(&bad, "{not json").unwrap();
        cli.camera = Some(bad);
        assert!(load_camera_file(&cli).is_err());
        let good = dir.join("good.json");
        std::fs::write(&good, "{}").unwrap();
        cli.camera = Some(good);
        assert!(load_camera_file(&cli).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flipbook_packer_tiles_row_major_with_padding() {
        use super::FlipbookPacker;
        // 3 frames of 2x1, cols=2 -> sheet 4x2, last tile zero-padded.
        let mut p = FlipbookPacker::new(3, 2, 1, Some(2), 24.0, "Test").unwrap();
        let f = |v: u8| -> Vec<u8> { vec![v; 8] };
        p.push_frame(&f(1)).unwrap();
        p.push_frame(&f(2)).unwrap();
        p.push_frame(&f(3)).unwrap();
        assert_eq!(p.total_w(), 4);
        assert_eq!(p.total_h(), 2);
        let expected: Vec<u8> = vec![
            1, 1, 1, 1, 1, 1, 1, 1, // frame 0 (2px)
            2, 2, 2, 2, 2, 2, 2, 2, // frame 1
            3, 3, 3, 3, 3, 3, 3, 3, // frame 2
            0, 0, 0, 0, 0, 0, 0, 0, // padding tile
        ];
        assert_eq!(p.sheet, expected);
        // 4th push exceeds the declared frame count.
        assert!(p.push_frame(&f(4)).is_err());
        let meta = p.meta_json();
        assert_eq!(meta["cols"], 2);
        assert_eq!(meta["rows"], 2);
        assert_eq!(meta["frames"], 3);
        assert_eq!(meta["fps"], 24.0);
        assert_eq!(meta["preset"], "Test");
    }

    #[test]
    fn flipbook_packer_rejects_bad_input() {
        use super::FlipbookPacker;
        let mut p = FlipbookPacker::new(2, 4, 4, None, 60.0, "X").unwrap();
        assert!(p.push_frame(&[0u8; 10]).is_err(), "size mismatch");
        // Cap: absurd frame count/dims must error before allocating.
        assert!(FlipbookPacker::new(100_000, 1920, 1080, None, 60.0, "X").is_err());
        assert!(FlipbookPacker::new(1, u32::MAX, 2, Some(4), 60.0, "X").is_err());
    }

    #[test]
    fn flipbook_crop_extracts_tile() {
        use super::{FlipbookPacker, flipbook_crop};
        let mut p = FlipbookPacker::new(3, 2, 2, Some(2), 60.0, "X").unwrap();
        let f0 = vec![1u8; 16];
        let f1 = vec![2u8; 16];
        let f2 = vec![3u8; 16];
        p.push_frame(&f0).unwrap();
        p.push_frame(&f1).unwrap();
        p.push_frame(&f2).unwrap();
        let mut out = Vec::new();
        let (w, h) = flipbook_crop(&p.sheet, p.total_w(), 2, 2, 2, 1, &mut out).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(out, f1);
        flipbook_crop(&p.sheet, p.total_w(), 2, 2, 2, 2, &mut out).unwrap();
        assert_eq!(out, f2);
        assert!(flipbook_crop(&p.sheet, p.total_w(), 2, 2, 0, 0, &mut out).is_err());
    }

    /// 16x16 RGBA fixture: four solid opaque quadrants + gradient.
    fn format_fixture() -> Vec<u8> {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for y in 0..16u32 {
            for x in 0..16u32 {
                let i = ((y * 16 + x) * 4) as usize;
                let (r, g, b) = match (x >= 8, y >= 8) {
                    (false, false) => (255, 0, 0),
                    (true, false) => (0, 255, 0),
                    (false, true) => (0, 0, 255),
                    (true, true) => (200, 180, 20),
                };
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                rgba[i + 3] = 255;
            }
        }
        rgba
    }

    #[test]
    fn encode_frame_magic_and_decode_back() {
        use super::encode_frame;
        use crate::ui::ExportFormat;
        let rgba = format_fixture();
        let center = |img: &image::RgbImage, x: u32, y: u32| img.get_pixel(x, y).0;
        let close = |a: [u8; 3], b: [u8; 3], tol: i32| {
            (0..3).all(|c| (a[c] as i32 - b[c] as i32).abs() <= tol)
        };

        let png = encode_frame(&rgba, 16, 16, ExportFormat::Png).unwrap();
        assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");
        let dec = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        assert_eq!(dec.as_raw(), rgba.as_slice(), "PNG lossless roundtrip");

        let jpg = encode_frame(&rgba, 16, 16, ExportFormat::Jpeg).unwrap();
        assert_eq!(&jpg[0..3], b"\xFF\xD8\xFF");
        let dec = image::load_from_memory_with_format(&jpg, image::ImageFormat::Jpeg)
            .unwrap()
            .to_rgb8();
        assert!(
            close(center(&dec, 4, 4), [255, 0, 0], 12),
            "jpeg TL quadrant"
        );
        assert!(
            close(center(&dec, 12, 12), [200, 180, 20], 12),
            "jpeg BR quadrant"
        );

        let webp = encode_frame(&rgba, 16, 16, ExportFormat::WebP).unwrap();
        assert_eq!(&webp[0..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");
        let dec = image::load_from_memory_with_format(&webp, image::ImageFormat::WebP)
            .unwrap()
            .to_rgba8();
        assert_eq!(dec.as_raw(), rgba.as_slice(), "WebP lossless roundtrip");

        let gif = encode_frame(&rgba, 16, 16, ExportFormat::Gif).unwrap();
        assert_eq!(&gif[0..6], b"GIF89a");
        let dec = image::load_from_memory_with_format(&gif, image::ImageFormat::Gif)
            .unwrap()
            .to_rgb8();
        assert_eq!(dec.dimensions(), (16, 16));
        assert!(close(center(&dec, 4, 4), [255, 0, 0], 2), "gif TL quadrant");
        assert!(
            close(center(&dec, 12, 4), [0, 255, 0], 2),
            "gif TR quadrant"
        );

        let tga = encode_frame(&rgba, 16, 16, ExportFormat::Tga).unwrap();
        assert_eq!(tga[2], 2);
        assert_eq!(tga.len(), 18 + rgba.len());
    }

    #[test]
    fn encode_frame_rejects_bad_input() {
        use super::encode_frame;
        use crate::ui::ExportFormat;
        // Length mismatch must Err, never panic (encoders assert).
        assert!(encode_frame(&[0u8; 8], 16, 16, ExportFormat::Png).is_err());
        assert!(encode_frame(&[0u8; 8], 16, 16, ExportFormat::Jpeg).is_err());
        assert!(encode_frame(&[0u8; 8], 16, 16, ExportFormat::WebP).is_err());
        assert!(encode_frame(&[], 0, 16, ExportFormat::Png).is_err());
        // Dimension limits for JPEG/GIF (u16 fields).
        assert!(encode_frame(&[], 65536, 1, ExportFormat::Jpeg).is_err());
        assert!(encode_frame(&[], 65536, 1, ExportFormat::Gif).is_err());
    }

    #[test]
    fn set_override_applies_point_lights() {
        let mut p = Params::default();
        apply_set_overrides(
            &mut p,
            &["point_lights=[{\"enabled\":true,\"position\":[2,5,2],\"color\":[1,0.4,0.1],\"intensity\":6,\"range\":10}]".to_string()],
        )
        .expect("point lights override");
        assert_eq!(p.point_lights.len(), 1);
        assert_eq!(p.point_lights[0].position, [2.0, 5.0, 2.0]);
    }

    #[test]
    fn render_dir_naming_and_uniqueness() {
        use super::{render_dir_name, unique_render_dir};
        assert_eq!(render_dir_name(false, 0), "sequence_1970-01-01_000000");
        // 1_700_000_000 = 2023-11-14T22:13:20Z (known epoch milestone).
        assert_eq!(
            render_dir_name(false, 1_700_000_000),
            "sequence_2023-11-14_221320"
        );
        assert_eq!(
            render_dir_name(true, 1_700_000_000),
            "flipbook_2023-11-14_221320"
        );
        let dir =
            std::env::temp_dir().join(format!("spectrum-renderdir-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = unique_render_dir(&dir, false, 1_700_000_000);
        assert_eq!(
            first.file_name().unwrap().to_str().unwrap(),
            "sequence_2023-11-14_221320"
        );
        std::fs::create_dir_all(&first).unwrap();
        let second = unique_render_dir(&dir, false, 1_700_000_000);
        assert_eq!(
            second.file_name().unwrap().to_str().unwrap(),
            "sequence_2023-11-14_221320-2"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_override_rejects_unknown_key() {
        let mut p = Params::default();
        assert!(apply_set_overrides(&mut p, &["bogus=1".to_string()]).is_err());
    }
}
