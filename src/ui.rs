//! egui interface: top bar, preset/transport panel (left), inspector
//! (right), status bar (bottom) and the central viewport overlays.
//!
//! The UI is immediate-mode and stateless per frame except for `AppState`;
//! actions the window loop must perform (reset, screenshot, sequence
//! export) are returned in `UiActions`.

use crate::params::{
    ColliderKind, DOMAIN_MAX, DOMAIN_MIN, DomainFace, EmitterShape, ForceKind, KeyInterp, LoopMode,
    MAX_COLLIDERS, MAX_EMITTERS, MAX_EXPLOSIONS, MAX_FORCES, MAX_POINT_LIGHTS, Params, PathKey,
    Preset, category_label, filter_preset_indices, user_exports_dir,
};
use egui::{Align, Color32, CornerRadius, Layout, RichText, ScrollArea, Slider, Vec2};

pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x29);
pub const PANEL_BG: Color32 = Color32::from_rgb(0x12, 0x16, 0x1D);
pub const PANEL_BG2: Color32 = Color32::from_rgb(0x17, 0x1C, 0x26);
pub const TEXT_MAIN: Color32 = Color32::from_rgb(0xE6, 0xE9, 0xEF);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8A, 0x93, 0xA3);

#[derive(Default)]
pub struct UiActions {
    pub reset_sim: bool,
    pub step_once: bool,
    pub screenshot: bool,
    pub export_sequence: bool,
    pub export_flipbook: bool,
    pub export_vdb: bool,
    pub frame_camera: bool,
    pub save_preset: Option<String>,
}

/// Export image format (issue #30). Lives in AppState/CLI, NOT in
/// Params — an export-destination preference like sequence_frames,
/// so preset switching never changes it (#29 class).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    #[default]
    Png,
    Jpeg,
    WebP,
    Gif,
    Tga,
    /// OpenEXR half-float linear HDR (issue #17). NOT routed through
    /// the u8 `encode_frame` — captures take the Rgba16Float path.
    Exr,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 6] = [
        ExportFormat::Png,
        ExportFormat::Jpeg,
        ExportFormat::WebP,
        ExportFormat::Gif,
        ExportFormat::Tga,
        ExportFormat::Exr,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Jpeg => "jpg",
            ExportFormat::WebP => "webp",
            ExportFormat::Gif => "gif",
            ExportFormat::Tga => "tga",
            ExportFormat::Exr => "exr",
        }
    }

    /// Short button/combo label.
    pub fn short_label(self) -> &'static str {
        match self {
            ExportFormat::Png => "PNG",
            ExportFormat::Jpeg => "JPEG",
            ExportFormat::WebP => "WebP",
            ExportFormat::Gif => "GIF",
            ExportFormat::Tga => "TGA",
            ExportFormat::Exr => "EXR",
        }
    }

    /// Combo label carrying the format's caveats.
    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Png => "PNG (lossless)",
            ExportFormat::Jpeg => "JPEG (no alpha)",
            ExportFormat::WebP => "WebP (lossless)",
            ExportFormat::Gif => "GIF (256-colour still)",
            ExportFormat::Tga => "TGA (uncompressed)",
            ExportFormat::Exr => "EXR (HDR linear, half float)",
        }
    }

    /// Parse a CLI `--format` value (case-insensitive; jpg/jpeg both).
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "png" => Some(ExportFormat::Png),
            "jpg" | "jpeg" => Some(ExportFormat::Jpeg),
            "webp" => Some(ExportFormat::WebP),
            "gif" => Some(ExportFormat::Gif),
            "tga" => Some(ExportFormat::Tga),
            "exr" | "openexr" => Some(ExportFormat::Exr),
            _ => None,
        }
    }
}

/// A finished flipbook sheet kept for the inspector preview (#21).
pub struct FlipbookSheet {
    pub rgba: Vec<u8>,
    pub total_w: u32,
    pub cols: u32,
    pub frame_w: u32,
    pub frame_h: u32,
    pub frames: u32,
    pub fps: f32,
}

pub struct PerfInfo {
    pub fps: f32,
    pub frame_ms: f32,
    pub sim_cpu_ms: f32,
    pub effective_steps: u32,
    /// Render scale actually in effect (may be below the slider value
    /// when auto-quality has traded pixels; issue #28).
    pub effective_scale: f32,
    pub auto_quality_active: bool,
    pub gpu_name: String,
    pub grid_res: u32,
    pub sim_time: f32,
    /// Steps since reset (repeat-loop counter display, issue #11).
    pub sim_frame: u64,
    /// GPU timestamp timings (issue #3); None when the feature is unavailable.
    pub gpu_sim_ms: Option<f32>,
    pub gpu_render_ms: Option<f32>,
    /// Process CPU % of total capacity (0 = unavailable on this platform).
    pub cpu_percent: f32,
    /// Process resident memory in MiB (0 = unavailable).
    pub ram_mb: f32,
    /// Estimated GPU field memory in MiB (7 sim textures + noise).
    pub vram_mb_est: f32,
}

pub struct AppState {
    pub params: Params,
    pub presets: Vec<Preset>,
    pub active_preset: String,
    pub playing: bool,
    /// A preset was just applied; the sim must reset this frame.
    pub pending_reset: bool,
    /// Logical-pixel rect of the central viewport (from last egui frame).
    pub viewport_rect: egui::Rect,
    /// Allocated outer left edge (logical px) of the right inspector
    /// this frame, captured at panel entry. The central viewport is
    /// clamped to it so the volume blit and overlays (view gizmo)
    /// end exactly where the panel begins, for the full height.
    pub inspector_panel_left: f32,
    pub frame_times: Vec<f32>,
    pub status: String,
    pub sequence_frames: u32,
    /// Export image format (#30; frozen per export like steps/scale).
    pub export_format: ExportFormat,
    pub export_dir_name: String,
    pub save_name: String,
    /// Text being edited for `params.seed`; committed on Enter/focus
    /// loss only, so regenerating the noise can't thrash mid-typing.
    pub seed_input: String,
    /// Preset library search text + category filter (issue #26).
    pub preset_query: String,
    pub preset_category: Option<String>,
    /// Preset thumbnail textures by preset name (issue #26 phase 2),
    /// loaded lazily from `<search dir>/thumbs/<stem>.png`;
    /// `preset_thumbs_tried` remembers misses so missing files are
    /// stat'ed once, not per frame.
    pub preset_thumbs: std::collections::HashMap<String, egui::TextureHandle>,
    pub preset_thumbs_tried: std::collections::HashSet<String>,
    /// Camera JSON path for import/export (issue #19 phase 2).
    pub camera_path: String,
    /// Backplate reference image (issue #19 phase 3): composited
    /// under the transparent volume in the viewport and in LDR
    /// exports. Editor preference like `camera_path` — not a Params
    /// field, so presets don't carry machine-local paths.
    pub backplate_path: String,
    pub backplate_enabled: bool,
    // mouse orbit state (physical pixels)
    pub cursor_phys: (f32, f32),
    pub dragging: Option<DragKind>,
    pub last_cursor: (f32, f32),
    // one-shot action flags set by draw() and consumed by the window loop
    pub want_reset: bool,
    pub want_step: bool,
    pub want_screenshot: bool,
    pub want_export: bool,
    pub want_export_flipbook: bool,
    pub want_export_vdb: bool,
    /// VDB import (issue #20 phase 2): path + one-shot action flag.
    pub want_import_vdb: bool,
    pub vdb_import_path: String,
    /// Snapshot cache controls (issue #23 phase 1): editor prefs, not
    /// Params fields (machine-local paths/cap, like `camera_path`).
    pub cache_record: bool,
    pub cache_dir: String,
    pub cache_max_mb: f32,
    pub cache_scrub: u32,
    pub cache_count: u32,
    pub cache_info: String,
    /// Scrubbable frame indices (issue #23 phase 2): recorded-order
    /// manifest indices (sparse-safe) or RAM-ring indices.
    pub cache_indices: Vec<u32>,
    /// Position within `cache_indices` shown by the Transport slider.
    pub cache_scrub_pos: usize,
    /// Frame index currently loaded from cache, if any.
    pub cache_loaded_index: Option<u32>,
    /// RAM ring cap in MiB (editor pref, like `cache_max_mb`).
    pub cache_ram_mb: f32,
    /// RAM ring occupancy text (frames · MiB), refreshed by Runtime.
    pub cache_ram_info: String,
    pub want_cache_load: bool,
    /// Explosion "Ignite now" (issue #35): consumed by the Runtime to
    /// stamp `ignition_frame` from the live sim clock.
    pub want_ignite_explosion: Option<usize>,
    // Flipbook inspector state (issue #21)
    pub flip_sheet: Option<FlipbookSheet>,
    pub flip_frame: u32,
    pub flip_playing: bool,
    pub flip_accum: f32,
    pub flip_texture: Option<egui::TextureHandle>,
    pub flip_shown_frame: Option<u32>,
    pub want_frame_camera: bool,
    pub want_save: Option<String>,
    /// Field selected in the Animation keyframe panel (UI-only).
    pub anim_field: String,
    // view gizmo interaction state
    pub gizmo_active: bool,
    pub gizmo_moved: f32,
    pub gizmo_press: Option<egui::Pos2>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragKind {
    Orbit,
    Pan,
    /// Ctrl+drag dolly (Blender-style zoom drag).
    Dolly,
}

pub fn apply_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = PANEL_BG;
    visuals.window_fill = PANEL_BG2;
    visuals.extreme_bg_color = Color32::from_rgb(0x0B, 0x0E, 0x14);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = egui::Stroke::new(1.0, TEXT_MAIN);
    visuals.hyperlink_color = ACCENT;
    visuals.widgets.noninteractive.bg_fill = PANEL_BG2;
    visuals.widgets.noninteractive.weak_bg_fill = PANEL_BG2;
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT_MUTED);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x1E, 0x25, 0x33);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x1E, 0x25, 0x33);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT_MAIN);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x2A, 0x33, 0x45);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.open.bg_fill = Color32::from_rgb(0x2A, 0x33, 0x45);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_corner_radius = CornerRadius::same(10);
    // No inset indent-guide lines: in the narrow inspector they sit
    // right against label first letters and read as a stray border
    // slicing the text. The panel separator is the only border.
    visuals.indent_has_left_vline = false;
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.menu_width = 240.0;
    // Compact slider rail (egui default 100) so the inspector can be
    // narrower without squeezing the value readout or the K button.
    style.spacing.slider_width = 64.0;
    // No scroll-area edge fades: the gradient washes out the
    // partially-visible row at the panel's bottom edge.
    style.spacing.scroll.fade.strength = 0.0;
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
    ctx.set_style_of(egui::Theme::Dark, std::sync::Arc::new(style));
}

impl AppState {
    pub fn new(params: Params, presets: Vec<Preset>, active_preset: String) -> Self {
        let seed_input = params.seed.to_string();
        Self {
            params,
            seed_input,
            preset_query: String::new(),
            preset_category: None,
            preset_thumbs: std::collections::HashMap::new(),
            preset_thumbs_tried: std::collections::HashSet::new(),
            camera_path: user_exports_dir().join("camera.json").display().to_string(),
            // SPECTRUM_BACKPLATE=<file> preloads a plate (debug/QA hook,
            // same pattern as SPECTRUM_DEBUG_CAMERA).
            backplate_path: std::env::var("SPECTRUM_BACKPLATE").unwrap_or_else(|_| {
                user_exports_dir()
                    .join("backplate.png")
                    .display()
                    .to_string()
            }),
            backplate_enabled: std::env::var_os("SPECTRUM_BACKPLATE").is_some(),
            presets,
            active_preset,
            playing: true,
            pending_reset: false,
            viewport_rect: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(800.0, 500.0)),
            inspector_panel_left: f32::NAN,
            frame_times: Vec::with_capacity(180),
            status: "Ready".to_string(),
            sequence_frames: 120,
            export_format: ExportFormat::Png,
            // Bundle-aware default (per-user app-support dir inside a
            // macOS .app, ./exports otherwise); user-editable in the UI.
            export_dir_name: user_exports_dir().join("sequence").display().to_string(),
            save_name: "My Preset".to_string(),
            cursor_phys: (0.0, 0.0),
            dragging: None,
            last_cursor: (0.0, 0.0),
            want_reset: false,
            want_step: false,
            want_screenshot: false,
            want_export: false,
            want_export_flipbook: false,
            flip_sheet: None,
            flip_frame: 0,
            flip_playing: false,
            flip_accum: 0.0,
            flip_texture: None,
            flip_shown_frame: None,
            want_export_vdb: false,
            want_import_vdb: false,
            vdb_import_path: user_exports_dir()
                .join("volumetric.vdb")
                .display()
                .to_string(),
            cache_record: false,
            cache_dir: user_exports_dir().join("cache").display().to_string(),
            cache_max_mb: crate::cache::DEFAULT_CACHE_MAX_MB,
            cache_scrub: 0,
            cache_count: 0,
            cache_info: String::new(),
            cache_indices: Vec::new(),
            cache_scrub_pos: 0,
            cache_loaded_index: None,
            cache_ram_mb: crate::cache::DEFAULT_RAM_CACHE_MAX_MB,
            cache_ram_info: String::new(),
            want_cache_load: false,
            want_ignite_explosion: None,
            want_frame_camera: false,
            want_save: None,
            anim_field: "flame_intensity".to_string(),
            gizmo_active: false,
            gizmo_moved: 0.0,
            gizmo_press: None,
        }
    }

    pub fn apply_preset(&mut self, idx: usize) {
        if let Some(p) = self.presets.get(idx) {
            // View/export preferences survive a preset switch (issue
            // #29): a preset defines the scene; the user's workstation,
            // viewport and export conditions stay put so looks can be
            // compared apples-to-apples. No built-in authors any of
            // these fields, so taking them from a preset only ever
            // reset the user to defaults. Headless preset loading is
            // deliberately NOT affected (deterministic scripted runs).
            // `domain_size` is deliberately NOT preserved: it is a
            // scene field (issue #32) — a preset authored for a
            // specific domain must resize the box (and resets).
            let prefs = (
                self.params.transparent_background,
                self.params.show_floor,
                self.params.show_bounds,
                self.params.auto_quality,
                self.params.resolution_scale,
                self.params.camera_fov_deg,
                self.params.background,
                self.params.exposure,
                self.params.fps,
                self.params.loop_frames,
                self.params.loop_mode,
                self.params.loop_blend_frames,
                self.params.show_object_outlines,
                self.params.render_pass.clone(),
                self.params.pass_pack.clone(),
            );
            self.params = p.params.clone();
            self.params.transparent_background = prefs.0;
            self.params.show_floor = prefs.1;
            self.params.show_bounds = prefs.2;
            self.params.auto_quality = prefs.3;
            self.params.resolution_scale = prefs.4;
            self.params.camera_fov_deg = prefs.5;
            self.params.background = prefs.6;
            self.params.exposure = prefs.7;
            self.params.fps = prefs.8;
            self.params.loop_frames = prefs.9;
            self.params.loop_mode = prefs.10;
            self.params.loop_blend_frames = prefs.11;
            self.params.show_object_outlines = prefs.12;
            self.params.render_pass = prefs.13;
            self.params.pass_pack = prefs.14;
            self.seed_input = self.params.seed.to_string();
            self.active_preset = p.name.clone();
            self.pending_reset = true;
            self.status = format!("Preset applied: {}", p.name);
        }
    }

    pub fn push_frame_time(&mut self, dt: f32) {
        self.frame_times.push(dt);
        if self.frame_times.len() > 180 {
            self.frame_times.remove(0);
        }
    }
}

#[allow(dead_code)]
fn section(ui: &mut egui::Ui, title: &str, sub: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().color(TEXT_MAIN).size(13.0));
        ui.label(RichText::new(sub).color(TEXT_MUTED).size(11.0));
    });
    ui.add_space(2.0);
    add(ui);
    ui.add_space(6.0);
    ui.separator();
}

/// Load `thumbs/<stem>.png` for a preset from any preset search dir
/// (issue #26 phase 2). None when no thumbnail file exists or it
/// fails to decode — the preset row falls back to text-only.
fn load_thumb_file(name: &str, ctx: &egui::Context) -> Option<egui::TextureHandle> {
    for dir in crate::params::preset_search_dirs() {
        let path = dir
            .join("thumbs")
            .join(format!("{}.png", crate::params::preset_file_stem(name)));
        if !path.exists() {
            continue;
        }
        let decoded = image::ImageReader::open(&path)
            .ok()
            .and_then(|r| r.decode().ok());
        if let Some(img) = decoded {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            return Some(ctx.load_texture(
                format!("preset_thumb_{name}"),
                egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                egui::TextureOptions::LINEAR,
            ));
        }
    }
    None
}

/// Display label for render-pass / pack-channel names (issue #16).
fn pass_label(name: &str) -> &'static str {
    match name {
        "depth" => "Depth",
        "smoke_mask" => "Smoke mask",
        "flame_mask" => "Flame mask",
        "emissive" => "Emissive",
        "temperature" => "Temperature",
        "alpha" => "Alpha (coverage)",
        "off" => "Off",
        _ => "Beauty",
    }
}

// ---- keyframe buttons (issue #12) ----
//
// Only Flame intensity and emitter Rate carry inline `K` buttons
// (the original layout); all other properties are keyframed from
// the Animation panel. Clicks are queued and applied once at the
// end of `draw`, after the mutable object borrows have ended.

const ANIM_PENDING_ID: &str = "spectrum.anim.pending";

fn queue_anim_key(ui: &egui::Ui, field: String, value: f32) {
    ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<(String, f32)>>(egui::Id::unique(ANIM_PENDING_ID))
            .push((field, value));
    });
}

fn take_anim_keys(ui: &egui::Ui) -> Vec<(String, f32)> {
    ui.ctx()
        .data_mut(|d| d.remove_temp::<Vec<(String, f32)>>(egui::Id::unique(ANIM_PENDING_ID)))
        .unwrap_or_default()
}

/// Like `slider_f32`, plus a `K` button that queues a keyframe at
/// the current frame for `field` (issue #12).
fn slider_f32_keyed(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: (f32, f32),
    suffix: &str,
    field: &str,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(TEXT_MAIN).size(12.5));
        let s = Slider::new(value, range.0..=range.1)
            .show_value(true)
            .suffix(suffix)
            .text("")
            .clamping(egui::SliderClamping::Always);
        ui.add(s);
        let frame = ui
            .ctx()
            .data(|d| d.get_temp::<u32>(egui::Id::unique("spectrum.anim.frame")))
            .unwrap_or(0);
        if ui
            .small_button(RichText::new("K").size(10.5))
            .on_hover_text(format!("Add keyframe for {field} at frame {frame}"))
            .clicked()
        {
            queue_anim_key(ui, field.to_string(), *value);
        }
    });
}

fn slider_f32(ui: &mut egui::Ui, label: &str, value: &mut f32, range: (f32, f32), suffix: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(TEXT_MAIN).size(12.5));
        let s = Slider::new(value, range.0..=range.1)
            .show_value(true)
            .suffix(suffix)
            .text("")
            .clamping(egui::SliderClamping::Always);
        ui.add(s);
    });
}

fn slider_u32(ui: &mut egui::Ui, label: &str, value: &mut u32, range: (u32, u32), suffix: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(TEXT_MAIN).size(12.5));
        let s = Slider::new(value, range.0..=range.1)
            .show_value(true)
            .suffix(suffix)
            .text("")
            .clamping(egui::SliderClamping::Always);
        ui.add(s);
    });
}

fn color_row(ui: &mut egui::Ui, label: &str, value: &mut [f32; 3]) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(TEXT_MAIN).size(12.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut rgb = [
                (value[0].clamp(0.0, 1.0) * 255.0) as u8,
                (value[1].clamp(0.0, 1.0) * 255.0) as u8,
                (value[2].clamp(0.0, 1.0) * 255.0) as u8,
            ];
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                value[0] = rgb[0] as f32 / 255.0;
                value[1] = rgb[1] as f32 / 255.0;
                value[2] = rgb[2] as f32 / 255.0;
            }
        });
    });
}

const PALETTES: [&str; 5] = ["Inferno", "Ember", "Blue Gas", "Toxic", "Custom"];

/// Blender-style view gizmo (top-right of the viewport): an orientation
/// sphere with X/Y/Z axes.  Dragging orbits (with 90° angle snapping);
/// clicking an axis tip snaps to that orthographic-style view.
fn view_gizmo(
    ui: &mut egui::Ui,
    viewport: egui::Rect,
    state: &mut AppState,
    camera: &mut crate::camera::CameraRig,
) {
    let radius = 40.0;
    let center = egui::pos2(
        viewport.max.x - radius - 16.0,
        viewport.min.y + radius + 16.0,
    );
    let painter = ui.painter_at(viewport);
    let (fwd, right, up) = camera.basis();
    let dot3 = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let axes: [([f32; 3], Color32, &str); 3] = [
        ([1.0, 0.0, 0.0], Color32::from_rgb(235, 95, 85), "X"),
        ([0.0, 1.0, 0.0], Color32::from_rgb(130, 215, 115), "Y"),
        ([0.0, 0.0, 1.0], Color32::from_rgb(100, 160, 250), "Z"),
    ];
    let tip_of = |axis: [f32; 3], sign: f32| -> egui::Pos2 {
        let d = egui::vec2(dot3(axis, right) * sign, -dot3(axis, up) * sign);
        center + d * (radius * 0.92)
    };

    // --- interaction ---
    let (down, delta, origin) = ui.ctx().input(|i| {
        let p = &i.pointer;
        (p.primary_down(), p.delta(), p.press_origin())
    });
    if down {
        if let Some(o) = origin
            && (o - center).length() <= radius + 8.0
        {
            if !state.gizmo_active {
                state.gizmo_active = true;
                state.gizmo_moved = 0.0;
                state.gizmo_press = Some(o);
            }
            if delta != egui::Vec2::ZERO {
                camera.orbit(delta.x, delta.y);
                camera.snap_angles();
                state.gizmo_moved += delta.length();
            }
        }
    } else if state.gizmo_active {
        state.gizmo_active = false;
        if state.gizmo_moved < 6.0
            && let Some(o) = state.gizmo_press
        {
            let mut best: Option<(f32, [f32; 3], f32)> = None;
            for (axis, _, _) in axes {
                for sign in [1.0f32, -1.0] {
                    let tip = tip_of(axis, sign);
                    let dist = (o - tip).length();
                    if dist < 20.0 && best.as_ref().is_none_or(|(b, _, _)| dist < *b) {
                        best = Some((dist, axis, sign));
                    }
                }
            }
            if let Some((_, axis, sign)) = best {
                if axis == [1.0, 0.0, 0.0] {
                    camera.goal.yaw = sign * std::f32::consts::FRAC_PI_2;
                    camera.goal.pitch = 0.0;
                } else if axis == [0.0, 0.0, 1.0] {
                    camera.goal.yaw = if sign > 0.0 {
                        0.0
                    } else {
                        std::f32::consts::PI
                    };
                    camera.goal.pitch = 0.0;
                } else {
                    camera.goal.pitch = if sign > 0.0 { 1.45 } else { -1.35 };
                }
            }
        }
        state.gizmo_press = None;
        state.gizmo_moved = 0.0;
    }

    // --- painting ---
    painter.circle_filled(
        center,
        radius,
        Color32::from_rgba_unmultiplied(12, 16, 23, 205),
    );
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(1.0, Color32::from_rgb(90, 102, 120)),
    );
    for (axis, col, _) in axes {
        // Negative axis: hollow dim ring (Blender gizmo style).
        let tip = tip_of(axis, -1.0);
        let dim = Color32::from_rgba_unmultiplied(col.r() / 2, col.g() / 2, col.b() / 2, 150);
        painter.line_segment([center, tip], egui::Stroke::new(1.5, dim));
        painter.circle_stroke(tip, 7.0, egui::Stroke::new(1.5, dim));
    }
    painter.circle_filled(center, 2.5, Color32::from_rgb(200, 210, 225));
    for (axis, col, label) in axes {
        let tip = tip_of(axis, 1.0);
        let facing = dot3(axis, fwd) < 0.0;
        let c = if facing {
            col
        } else {
            Color32::from_rgba_unmultiplied(col.r() / 2, col.g() / 2, col.b() / 2, 190)
        };
        let dir = tip - center;
        let edge = if dir.length() > 1.0 {
            tip - dir.normalized() * 10.0
        } else {
            tip
        };
        painter.line_segment([center, edge], egui::Stroke::new(2.0, c));
        // Lettered endpoint disc (Blender gizmo style).
        painter.circle_filled(tip, 11.0, c);
        painter.text(
            tip,
            Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(12.0),
            Color32::from_rgb(10, 13, 20),
        );
    }
    if camera.ortho {
        painter.text(
            center + egui::vec2(0.0, radius + 10.0),
            Align2::CENTER_CENTER,
            "ORTHO",
            egui::FontId::proportional(10.0),
            ACCENT,
        );
    }
}

// ---------- object outlines (issue #31) ----------
//
// Editor-only viewport overlays for the domain box and every physical
// object (emitters, forces, colliders, point lights). egui paints
// AFTER the volume blit, so outlines are inherently viewable through
// the volumetrics; they are never baked into snapshots/sequences
// (those go through encode_volume only). Geometry is built as pure
// world-space segments (`build_object_outlines`, unit-tested) and
// projected by inverting the ray construction in render.wgsl.

type V3 = [f32; 3];

#[derive(Clone, Copy, Debug)]
struct OutlineSeg {
    a: V3,
    b: V3,
    color: Color32,
    width: f32,
}

#[derive(Clone, Debug)]
struct OutlineLabel {
    pos: V3,
    text: String,
    color: Color32,
}

fn out_domain() -> Color32 {
    Color32::from_rgba_unmultiplied(115, 155, 195, 200)
}
fn out_emitter() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 150, 60, 230)
}
fn out_force() -> Color32 {
    Color32::from_rgba_unmultiplied(110, 205, 255, 230)
}
fn out_collider() -> Color32 {
    Color32::from_rgba_unmultiplied(240, 120, 215, 230)
}

fn vadd(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vsub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vscale(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn vdot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn vfinite(a: V3) -> bool {
    a.iter().all(|v| v.is_finite())
}

/// Orthonormal (u, v) spanning the plane perpendicular to `axis`:
/// v = axis × u, so (u, v, axis) is right-handed.
fn tangent_basis(axis: V3) -> (V3, V3) {
    let a = crate::camera::norm(axis);
    let reference = if a[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = crate::camera::norm(crate::camera::cross(a, reference));
    let v = crate::camera::cross(a, u);
    (u, v)
}

fn push_seg(segs: &mut Vec<OutlineSeg>, a: V3, b: V3, color: Color32, width: f32) {
    if vfinite(a) && vfinite(b) {
        segs.push(OutlineSeg { a, b, color, width });
    }
}

/// Arc of the ellipse centre + u·cosθ·ru + v·sinθ·rv, θ from a0 to a1.
#[allow(clippy::too_many_arguments)]
fn push_arc(
    segs: &mut Vec<OutlineSeg>,
    center: V3,
    u: V3,
    v: V3,
    ru: f32,
    rv: f32,
    a0: f32,
    a1: f32,
    color: Color32,
    width: f32,
) {
    let sweep = (a1 - a0).abs();
    let n = ((sweep / (std::f32::consts::TAU / 28.0)).ceil() as i32).clamp(2, 28);
    let mut prev: Option<V3> = None;
    for i in 0..=n {
        let t = a0 + (a1 - a0) * (i as f32 / n as f32);
        let p = vadd(
            center,
            vadd(vscale(u, t.cos() * ru), vscale(v, t.sin() * rv)),
        );
        if let Some(q) = prev {
            push_seg(segs, q, p, color, width);
        }
        prev = Some(p);
    }
}

fn push_ellipsoid_wire(segs: &mut Vec<OutlineSeg>, center: V3, radii: V3, color: Color32) {
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let tau = std::f32::consts::TAU;
    push_arc(segs, center, x, y, radii[0], radii[1], 0.0, tau, color, 1.5);
    push_arc(segs, center, x, z, radii[0], radii[2], 0.0, tau, color, 1.5);
    push_arc(segs, center, y, z, radii[1], radii[2], 0.0, tau, color, 1.5);
}

fn push_box_wire(segs: &mut Vec<OutlineSeg>, center: V3, half: V3, color: Color32, width: f32) {
    let c = |sx: f32, sy: f32, sz: f32| vadd(center, [sx * half[0], sy * half[1], sz * half[2]]);
    let corners = [
        c(-1.0, -1.0, -1.0),
        c(1.0, -1.0, -1.0),
        c(1.0, -1.0, 1.0),
        c(-1.0, -1.0, 1.0),
        c(-1.0, 1.0, -1.0),
        c(1.0, 1.0, -1.0),
        c(1.0, 1.0, 1.0),
        c(-1.0, 1.0, 1.0),
    ];
    for i in 0..4 {
        push_seg(segs, corners[i], corners[(i + 1) % 4], color, width);
        push_seg(segs, corners[i + 4], corners[4 + (i + 1) % 4], color, width);
        push_seg(segs, corners[i], corners[i + 4], color, width);
    }
}

/// Straight arrow: shaft from `from` along unit `dir` for `len`, with a
/// two-wing head at the tip.
fn push_arrow(segs: &mut Vec<OutlineSeg>, from: V3, dir: V3, len: f32, color: Color32) {
    if !(len.is_finite() && len > 0.0) || !vdot(dir, dir).is_finite() {
        return;
    }
    let d = crate::camera::norm(dir);
    let tip = vadd(from, vscale(d, len));
    push_seg(segs, from, tip, color, 2.0);
    let head = (len * 0.28).min(0.35);
    let (u, _) = tangent_basis(d);
    let base = vsub(tip, vscale(d, head));
    let wing = head * 0.5;
    push_seg(segs, tip, vadd(base, vscale(u, wing)), color, 2.0);
    push_seg(segs, tip, vsub(base, vscale(u, wing)), color, 2.0);
}

/// Segment of the line centre ± t·dir clipped to the domain box
/// [0, domain]³ (slab test); None when it misses the box entirely.
fn clip_line_to_domain(center: V3, dir: V3, domain: f32) -> Option<(V3, V3)> {
    let d = crate::camera::norm(dir);
    let mut t0 = f32::NEG_INFINITY;
    let mut t1 = f32::INFINITY;
    for i in 0..3 {
        if d[i].abs() < 1e-9 {
            if center[i] < 0.0 || center[i] > domain {
                return None;
            }
        } else {
            let mut ta = (0.0 - center[i]) / d[i];
            let mut tb = (domain - center[i]) / d[i];
            if ta > tb {
                std::mem::swap(&mut ta, &mut tb);
            }
            t0 = t0.max(ta);
            t1 = t1.min(tb);
        }
    }
    if t1 < t0 {
        return None;
    }
    Some((vadd(center, vscale(d, t0)), vadd(center, vscale(d, t1))))
}

fn sane_radius(r: f32) -> bool {
    r.is_finite() && r > 0.0
}

/// World-space outline segments + labels for the domain box and every
/// enabled object. Radii replicate the sim shapes (sources.wgsl,
/// object_forces.wgsl, collider SDFs) so the glyph matches the field
/// actually applied. Disabled objects are skipped (the point-light
/// compaction precedent); a disabled object cannot be edited by
/// dragging its outline anyway.
fn build_object_outlines(params: &Params, frame: u32) -> (Vec<OutlineSeg>, Vec<OutlineLabel>) {
    let mut segs = Vec::new();
    let mut labels = Vec::new();
    let domain = params.domain();
    let h = domain / params.grid_res.max(1) as f32;
    let tau = std::f32::consts::TAU;

    // Domain box: 12 edges of [0, domain]³.
    push_box_wire(
        &mut segs,
        [domain * 0.5, domain * 0.5, domain * 0.5],
        [domain * 0.5, domain * 0.5, domain * 0.5],
        out_domain(),
        1.0,
    );

    // ---- emitters ----
    for (i, e) in params.emitters.iter().enumerate() {
        // Issue #8: the wireframe follows the animated path.
        let emitter_pos = e
            .sample_path(frame as f32, params.fps)
            .map(|(p, _)| p)
            .unwrap_or(e.position);
        if !e.enabled || !vfinite(emitter_pos) || !sane_radius(e.radius) {
            continue;
        }
        let c = emitter_pos;
        let r = e.radius;
        let hh = (e.height * 0.5).max(h * 1.5);
        match e.shape {
            EmitterShape::Disc => {
                push_ellipsoid_wire(&mut segs, c, [r, (r * 0.45).max(h * 1.5), r], out_emitter())
            }
            EmitterShape::Sphere => push_ellipsoid_wire(&mut segs, c, [r, r, r], out_emitter()),
            EmitterShape::Box => push_box_wire(&mut segs, c, [r, hh, r], out_emitter(), 1.5),
            EmitterShape::Cylinder => {
                for sy in [-1.0, 1.0] {
                    push_arc(
                        &mut segs,
                        vadd(c, [0.0, sy * hh, 0.0]),
                        [1.0, 0.0, 0.0],
                        [0.0, 0.0, 1.0],
                        r,
                        r,
                        0.0,
                        tau,
                        out_emitter(),
                        1.5,
                    );
                }
                for sx in [-1.0, 0.0, 1.0] {
                    for sz in [-1.0, 0.0, 1.0] {
                        if (sx == 0.0) == (sz == 0.0) {
                            continue;
                        }
                        push_seg(
                            &mut segs,
                            vadd(c, [sx * r, -hh, sz * r]),
                            vadd(c, [sx * r, hh, sz * r]),
                            out_emitter(),
                            1.5,
                        );
                    }
                }
            }
            EmitterShape::Capsule => {
                let seg_half = (e.height * 0.5 - r).max(0.0);
                for sy in [-1.0, 1.0] {
                    push_arc(
                        &mut segs,
                        vadd(c, [0.0, sy * seg_half, 0.0]),
                        [1.0, 0.0, 0.0],
                        [0.0, 0.0, 1.0],
                        r,
                        r,
                        0.0,
                        tau,
                        out_emitter(),
                        1.5,
                    );
                }
                // Meridians: straight sides + semicircular caps.
                for u in [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]] {
                    for s in [-1.0, 1.0] {
                        let a = vadd(c, vadd(vscale(u, s * r), [0.0, -seg_half, 0.0]));
                        let b = vadd(c, vadd(vscale(u, s * r), [0.0, seg_half, 0.0]));
                        push_seg(&mut segs, a, b, out_emitter(), 1.5);
                        push_arc(
                            &mut segs,
                            vadd(c, [0.0, seg_half, 0.0]),
                            u,
                            [0.0, 1.0, 0.0],
                            r,
                            r,
                            if s > 0.0 { 0.0 } else { std::f32::consts::PI },
                            if s > 0.0 { std::f32::consts::PI } else { tau },
                            out_emitter(),
                            1.5,
                        );
                        push_arc(
                            &mut segs,
                            vadd(c, [0.0, -seg_half, 0.0]),
                            u,
                            [0.0, 1.0, 0.0],
                            r,
                            r,
                            if s > 0.0 { std::f32::consts::PI } else { 0.0 },
                            if s > 0.0 { tau } else { std::f32::consts::PI },
                            out_emitter(),
                            1.5,
                        );
                    }
                }
            }
        }
        // Up-draught arrow (sources.wgsl: vel.y += 2.4·rate·dt·fall).
        let up_len = (0.6 + 0.3 * e.rate).min(domain * 0.6);
        push_arrow(&mut segs, c, [0.0, 1.0, 0.0], up_len, out_emitter());
        // Swirl arc (tangent = rel × +Y; increasing angle in XZ).
        if e.swirl.is_finite() && e.swirl > 0.05 {
            let arc_r = r.max(0.2);
            let sweep = tau * 0.66;
            push_arc(
                &mut segs,
                c,
                [1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                arc_r,
                arc_r,
                0.0,
                sweep,
                out_emitter(),
                2.0,
            );
            let tangent = [-sweep.sin(), 0.0, sweep.cos()];
            let end = vadd(c, [sweep.cos() * arc_r, 0.0, sweep.sin() * arc_r]);
            push_arrow(&mut segs, end, tangent, 0.3, out_emitter());
        }
        labels.push(OutlineLabel {
            pos: c,
            text: format!("E{}", i + 1),
            color: out_emitter(),
        });
    }

    // ---- force objects ----
    for (i, f) in params.forces.iter().enumerate() {
        if !f.enabled || !vfinite(f.position) || !sane_radius(f.radius) {
            continue;
        }
        let c = f.position;
        let r = f.radius;
        let axis = crate::camera::norm(f.axis);
        match f.kind {
            ForceKind::Point => {
                push_ellipsoid_wire(&mut segs, c, [r, r, r], out_force());
                // Six pole arrows: outward = repel (+), inward = attract (−).
                let sign = if f.strength >= 0.0 { 1.0 } else { -1.0 };
                let len = (0.4 + 0.012 * f.strength.abs()).min(1.6);
                for d in [
                    [1.0, 0.0, 0.0],
                    [-1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [0.0, -1.0, 0.0],
                    [0.0, 0.0, 1.0],
                    [0.0, 0.0, -1.0],
                ] {
                    if sign > 0.0 {
                        push_arrow(&mut segs, vadd(c, vscale(d, r * 0.25)), d, len, out_force());
                    } else {
                        push_arrow(
                            &mut segs,
                            vadd(c, vscale(d, r * 0.25 + len)),
                            vscale(d, -1.0),
                            len,
                            out_force(),
                        );
                    }
                }
            }
            ForceKind::Vortex => {
                let (u, v) = tangent_basis(axis);
                let finite = f.axial_half_len.is_finite() && f.axial_half_len > 0.01;
                let sign = if f.strength >= 0.0 { 1.0 } else { -1.0 };
                // Force tangent is sign·cross(perp, axis) = −sign·d(perp)/dθ
                // in the (u, v, axis) frame: positive spins at decreasing θ.
                let sweep = -sign * tau * 0.75;
                push_arc(&mut segs, c, u, v, r, r, 0.0, sweep, out_force(), 2.0);
                let perp_end = vadd(vscale(u, sweep.cos()), vscale(v, sweep.sin()));
                let tangent = vscale(crate::camera::cross(perp_end, axis), sign);
                push_arrow(
                    &mut segs,
                    vadd(c, vscale(perp_end, r)),
                    tangent,
                    0.3,
                    out_force(),
                );
                if finite {
                    for s in [-1.0, 1.0] {
                        push_arc(
                            &mut segs,
                            vadd(c, vscale(axis, s * f.axial_half_len)),
                            u,
                            v,
                            r,
                            r,
                            0.0,
                            tau,
                            out_force(),
                            1.5,
                        );
                    }
                    push_seg(
                        &mut segs,
                        vadd(c, vscale(axis, -f.axial_half_len)),
                        vadd(c, vscale(axis, f.axial_half_len)),
                        out_force(),
                        1.0,
                    );
                } else if let Some((a, b)) = clip_line_to_domain(c, axis, domain) {
                    push_seg(&mut segs, a, b, out_force(), 1.0);
                }
            }
            ForceKind::Line => {
                let hl = if f.axial_half_len.is_finite() && f.axial_half_len > 0.05 {
                    f.axial_half_len
                } else {
                    r.max(0.3)
                };
                let (a, b) = (vadd(c, vscale(axis, -hl)), vadd(c, vscale(axis, hl)));
                let (u, v) = tangent_basis(axis);
                for end in [a, b] {
                    push_arc(&mut segs, end, u, v, r, r, 0.0, tau, out_force(), 1.5);
                }
                // Duct arrow along the segment: head downstream.
                if f.strength >= 0.0 {
                    push_arrow(&mut segs, a, axis, 2.0 * hl, out_force());
                } else {
                    push_arrow(&mut segs, b, vscale(axis, -1.0), 2.0 * hl, out_force());
                }
            }
        }
        labels.push(OutlineLabel {
            pos: c,
            text: format!("F{}", i + 1),
            color: out_force(),
        });
    }

    // ---- colliders ----
    for (i, col) in params.colliders.iter().enumerate() {
        if !col.enabled || !vfinite(col.position) {
            continue;
        }
        let c = col.position;
        match col.kind {
            ColliderKind::Sphere => {
                if sane_radius(col.radius) {
                    push_ellipsoid_wire(&mut segs, c, [col.radius; 3], out_collider());
                }
            }
            ColliderKind::Box => {
                if col.size.iter().all(|s| s.is_finite() && *s > 0.0) {
                    push_box_wire(
                        &mut segs,
                        c,
                        [col.size[0] * 0.5, col.size[1] * 0.5, col.size[2] * 0.5],
                        out_collider(),
                        1.5,
                    );
                }
            }
            ColliderKind::Plane => {
                // Solid is opposite the normal: 4×4-unit patch at the
                // surface + arrow into the free side (+normal).
                let n = crate::camera::norm(col.normal);
                let (u, v) = tangent_basis(n);
                let half_patch = 2.0f32;
                let corners = [
                    vadd(c, vadd(vscale(u, -half_patch), vscale(v, -half_patch))),
                    vadd(c, vadd(vscale(u, half_patch), vscale(v, -half_patch))),
                    vadd(c, vadd(vscale(u, half_patch), vscale(v, half_patch))),
                    vadd(c, vadd(vscale(u, -half_patch), vscale(v, half_patch))),
                ];
                for k in 0..4 {
                    push_seg(
                        &mut segs,
                        corners[k],
                        corners[(k + 1) % 4],
                        out_collider(),
                        1.5,
                    );
                }
                push_arrow(&mut segs, c, n, 1.5, out_collider());
            }
        }
        labels.push(OutlineLabel {
            pos: c,
            text: format!("C{}", i + 1),
            color: out_collider(),
        });
    }

    // ---- point lights ----
    for (i, l) in params.point_lights.iter().enumerate() {
        if !l.enabled || !vfinite(l.position) || !sane_radius(l.range) {
            continue;
        }
        let c = l.position;
        let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
        let color = Color32::from_rgba_unmultiplied(
            to_byte(l.color[0]),
            to_byte(l.color[1]),
            to_byte(l.color[2]),
            220,
        );
        push_ellipsoid_wire(&mut segs, c, [l.range; 3], color);
        // Centre marker: three short axis ticks.
        let m = 0.18f32;
        for d in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            push_seg(
                &mut segs,
                vsub(c, vscale(d, m)),
                vadd(c, vscale(d, m)),
                color,
                2.0,
            );
        }
        labels.push(OutlineLabel {
            pos: c,
            text: format!("L{}", i + 1),
            color,
        });
    }

    (segs, labels)
}

/// View-space projection matching render.wgsl's ray construction
/// (perspective: rd ∝ fwd + right·ndc.x·tanHalf·aspect + up·ndc.y·tanHalf;
/// ortho: halfH = dist·tanHalf, halfW = halfH·aspect).
struct ViewProj {
    eye: V3,
    fwd: V3,
    right: V3,
    up: V3,
    tan_half: f32,
    aspect: f32,
    ortho: bool,
    dist: f32,
}

impl ViewProj {
    fn to_view(&self, p: V3) -> (f32, f32, f32) {
        let rel = vsub(p, self.eye);
        (
            vdot(rel, self.right),
            vdot(rel, self.up),
            vdot(rel, self.fwd),
        )
    }

    fn ndc(&self, x: f32, y: f32, depth: f32) -> Option<(f32, f32)> {
        if self.ortho {
            let half_h = self.dist * self.tan_half;
            if !(half_h > 0.0 && half_h.is_finite()) {
                return None;
            }
            Some((x / (half_h * self.aspect), y / half_h))
        } else {
            if !(depth > 1e-3 && self.tan_half > 0.0) {
                return None;
            }
            Some((
                x / (depth * self.tan_half * self.aspect),
                y / (depth * self.tan_half),
            ))
        }
    }

    fn project(&self, p: V3, rect: egui::Rect) -> Option<egui::Pos2> {
        let (x, y, depth) = self.to_view(p);
        let (nx, ny) = self.ndc(x, y, depth)?;
        Some(egui::pos2(
            rect.min.x + (nx + 1.0) * 0.5 * rect.width(),
            rect.min.y + (1.0 - ny) * 0.5 * rect.height(),
        ))
    }

    /// Project a world segment, clipping to the near plane in
    /// perspective (ortho keeps both ends, like the parallel rays).
    fn project_segment(&self, a: V3, b: V3, rect: egui::Rect) -> Option<(egui::Pos2, egui::Pos2)> {
        let (ax, ay, az) = self.to_view(a);
        let (bx, by, bz) = self.to_view(b);
        if self.ortho {
            let pa = self.ndc(ax, ay, az).map(|(nx, ny)| {
                egui::pos2(
                    rect.min.x + (nx + 1.0) * 0.5 * rect.width(),
                    rect.min.y + (1.0 - ny) * 0.5 * rect.height(),
                )
            })?;
            let pb = self.ndc(bx, by, bz).map(|(nx, ny)| {
                egui::pos2(
                    rect.min.x + (nx + 1.0) * 0.5 * rect.width(),
                    rect.min.y + (1.0 - ny) * 0.5 * rect.height(),
                )
            })?;
            Some((pa, pb))
        } else {
            let near = 0.1f32;
            let (a2, b2) = match (az >= near, bz >= near) {
                (true, true) => ((ax, ay, az), (bx, by, bz)),
                (false, false) => return None,
                (true, false) => {
                    let t = (near - az) / (bz - az);
                    ((ax, ay, az), (ax + (bx - ax) * t, ay + (by - ay) * t, near))
                }
                (false, true) => {
                    let t = (near - bz) / (az - bz);
                    ((ax + (bx - ax) * t, ay + (by - ay) * t, near), (bx, by, bz))
                }
            };
            let pa = self.project_view(a2, rect)?;
            let pb = self.project_view(b2, rect)?;
            Some((pa, pb))
        }
    }

    fn project_view(&self, v: (f32, f32, f32), rect: egui::Rect) -> Option<egui::Pos2> {
        let (nx, ny) = self.ndc(v.0, v.1, v.2)?;
        Some(egui::pos2(
            rect.min.x + (nx + 1.0) * 0.5 * rect.width(),
            rect.min.y + (1.0 - ny) * 0.5 * rect.height(),
        ))
    }
}

fn object_outlines_overlay(
    ui: &egui::Ui,
    viewport: egui::Rect,
    state: &AppState,
    camera: &crate::camera::CameraRig,
    frame: u32,
    evaluated: &Params,
) {
    if viewport.width() <= 1.0 || viewport.height() <= 1.0 {
        return;
    }
    let (fwd, right, up) = camera.basis();
    let view = ViewProj {
        eye: camera.eye(),
        fwd,
        right,
        up,
        tan_half: (state.params.camera_fov_deg * 0.5).to_radians().tan(),
        aspect: viewport.width() / viewport.height(),
        ortho: camera.ortho,
        dist: camera.current.dist,
    };
    let (segs, labels) = build_object_outlines(evaluated, frame);
    let painter = ui.painter_at(viewport);
    for s in &segs {
        if let Some((pa, pb)) = view.project_segment(s.a, s.b, viewport) {
            painter.line_segment([pa, pb], egui::Stroke::new(s.width, s.color));
        }
    }
    for label in &labels {
        if let Some(p) = view.project(label.pos, viewport) {
            let at = p + egui::vec2(7.0, -7.0);
            // Dark halo so the label reads over bright smoke/flame.
            painter.text(
                at + egui::vec2(1.0, 1.0),
                Align2::LEFT_CENTER,
                &label.text,
                egui::FontId::proportional(11.0),
                Color32::from_rgba_unmultiplied(0, 0, 0, 170),
            );
            painter.text(
                at,
                Align2::LEFT_CENTER,
                &label.text,
                egui::FontId::proportional(11.0),
                label.color,
            );
        }
    }
}

pub fn draw(
    ui: &mut egui::Ui,
    state: &mut AppState,
    perf: &PerfInfo,
    camera: &mut crate::camera::CameraRig,
) -> UiActions {
    let mut actions = UiActions::default();
    let ctx = ui.ctx().clone();
    let cur_frame_for_keys = perf.sim_frame.min(u32::MAX as u64) as u32;
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique("spectrum.anim.frame"), cur_frame_for_keys);
    });

    // Keyboard shortcuts (ignored while typing in a text field).
    if !ctx.egui_wants_keyboard_input() {
        ctx.input(|i| {
            if i.key_pressed(egui::Key::Space) {
                state.playing = !state.playing;
            }
            if i.key_pressed(egui::Key::R) {
                actions.reset_sim = true;
            }
            if i.key_pressed(egui::Key::F) {
                actions.frame_camera = true;
            }
            if i.key_pressed(egui::Key::S) {
                actions.screenshot = true;
            }
        });
    }

    // ---------- top bar ----------
    egui::Panel::top("topbar")
        .frame(
            egui::Frame::new()
                .fill(PANEL_BG)
                .inner_margin(egui::Margin::symmetric(14, 8)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").color(ACCENT).size(15.0));
                ui.label(
                    RichText::new("SPECTRUM")
                        .strong()
                        .color(TEXT_MAIN)
                        .size(16.0),
                );
                ui.label(
                    RichText::new("volumetric fire & smoke")
                        .color(TEXT_MUTED)
                        .size(12.0),
                );
                ui.add_space(18.0);
                let play_label = if state.playing { "Pause" } else { "Play" };
                if ui
                    .button(RichText::new(play_label).color(if state.playing {
                        TEXT_MUTED
                    } else {
                        TEXT_MAIN
                    }))
                    .clicked()
                {
                    state.playing = !state.playing;
                }
                if ui.button("Step").clicked() {
                    actions.step_once = true;
                }
                if ui.button("Reset sim").clicked() {
                    actions.reset_sim = true;
                }
                ui.add_space(14.0);
                ui.label(
                    RichText::new(format!("Preset: {}", state.active_preset))
                        .color(TEXT_MAIN)
                        .size(13.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let badge = if perf.auto_quality_active {
                        format!(
                            "AUTO · {} steps · ×{:.2}",
                            perf.effective_steps, perf.effective_scale
                        )
                    } else {
                        format!("{} steps", perf.effective_steps)
                    };
                    ui.label(RichText::new(badge).color(ACCENT).size(12.0).strong());
                    ui.label(
                        RichText::new(format!("{:.0} fps", perf.fps))
                            .color(TEXT_MUTED)
                            .size(12.0),
                    );
                });
            });
        });

    // ---------- bottom status bar ----------
    // Shown before the side panels on purpose: egui allocates panels
    // in show order, so bars first means the side panels tile against
    // the status bar instead of this frame's fill overshooting into
    // them (it covered the inspector's bottom-row first letters).
    egui::Panel::bottom("statusbar")
        .frame(
            egui::Frame::new()
                .fill(PANEL_BG)
                .inner_margin(egui::Margin::symmetric(14, 6)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // FPS graph
                let (rect, _resp) =
                    ui.allocate_exact_size(Vec2::new(150.0, 22.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    CornerRadius::same(4),
                    Color32::from_rgb(0x0B, 0x0E, 0x14),
                );
                let n = state.frame_times.len();
                if n > 1 {
                    let mut pts = Vec::with_capacity(n);
                    for (i, dt) in state.frame_times.iter().enumerate() {
                        let x = rect.left() + rect.width() * (i as f32 / (n - 1) as f32);
                        let y = rect.bottom() - (dt * 240.0).clamp(1.0, rect.height() - 2.0);
                        pts.push(egui::pos2(x, y));
                    }
                    painter.add(egui::Shape::line(pts, egui::Stroke::new(1.5, ACCENT)));
                    // 60fps guide line (16.7ms)
                    let gy = rect.bottom() - (0.0167f32 * 240.0f32).clamp(1.0, rect.height() - 2.0);
                    painter.line_segment(
                        [egui::pos2(rect.left(), gy), egui::pos2(rect.right(), gy)],
                        egui::Stroke::new(1.0, Color32::from_rgb(0x3A, 0x44, 0x55)),
                    );
                }
                // Status messages (export progress/errors, saves) —
                // always visible here; previously buried at the bottom
                // of the scrolling left panel (#21 follow-up).
                if !state.status.is_empty() && state.status != "Ready" {
                    ui.label(
                        RichText::new(&state.status)
                            .color(Color32::from_rgb(0x9F, 0xC8, 0x8F))
                            .size(12.0),
                    );
                    ui.separator();
                }
                ui.label(
                    RichText::new(format!("{:.0} fps · {:.1} ms", perf.fps, perf.frame_ms))
                        .color(TEXT_MAIN)
                        .size(12.0),
                );
                ui.label(
                    RichText::new(format!("sim {:.1} ms cpu", perf.sim_cpu_ms))
                        .color(TEXT_MUTED)
                        .size(12.0),
                );
                ui.label(
                    RichText::new(format!(
                        "grid {}³ · {} steps",
                        perf.grid_res, perf.effective_steps
                    ))
                    .color(TEXT_MUTED)
                    .size(12.0),
                );
                match (perf.gpu_sim_ms, perf.gpu_render_ms) {
                    (Some(s), Some(r)) => {
                        ui.label(
                            RichText::new(format!("GPU sim {s:.1}ms · render {r:.1}ms"))
                                .color(TEXT_MUTED)
                                .size(12.0),
                        );
                    }
                    _ => {
                        ui.label(RichText::new("GPU —").color(TEXT_MUTED).size(12.0));
                    }
                }
                if perf.cpu_percent > 0.0 || perf.ram_mb > 0.0 {
                    ui.label(
                        RichText::new(format!(
                            "CPU {:.0}% · RAM {:.0}MB · VRAM ~{:.0}MB",
                            perf.cpu_percent, perf.ram_mb, perf.vram_mb_est
                        ))
                        .color(TEXT_MUTED)
                        .size(12.0),
                    );
                } else {
                    ui.label(
                        RichText::new(format!("VRAM ~{:.0}MB", perf.vram_mb_est))
                            .color(TEXT_MUTED)
                            .size(12.0),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(&perf.gpu_name).color(TEXT_MUTED).size(12.0));
                });
            });
        });

    // ---------- left panel: presets + transport + export ----------
    egui::Panel::left("left")
        .resizable(true)
        .default_size(272.0)
        .min_size(220.0)
        .max_size(380.0)
        .frame(
            egui::Frame::new()
                .fill(PANEL_BG)
                .inner_margin(egui::Margin::symmetric(12, 10)),
        )
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("left_scroll")
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("PRESET LIBRARY")
                            .color(TEXT_MUTED)
                            .size(11.0)
                            .strong(),
                    );
                    ui.add_space(6.0);
                    // Search + category filter (issue #26). Shortcuts are
                    // already gated by egui_wants_keyboard_input, so typing
                    // here cannot trigger Space/R/F/S transport actions.
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.preset_query)
                                .desired_width(170.0)
                                .hint_text("Search presets…"),
                        );
                        if !state.preset_query.is_empty() && ui.small_button("×").clicked() {
                            state.preset_query.clear();
                        }
                    });
                    {
                        // Category chips in first-appearance order.
                        let mut cats: Vec<String> = Vec::new();
                        for p in &state.presets {
                            let l = category_label(p).to_string();
                            if !cats.contains(&l) {
                                cats.push(l);
                            }
                        }
                        ui.horizontal_wrapped(|ui| {
                            let all_active = state.preset_category.is_none();
                            if ui.selectable_label(all_active, "All").clicked() {
                                state.preset_category = None;
                            }
                            for c in &cats {
                                let active = state.preset_category.as_deref() == Some(c.as_str());
                                if ui.selectable_label(active, c.as_str()).clicked() {
                                    state.preset_category =
                                        if active { None } else { Some(c.clone()) };
                                }
                            }
                        });
                    }
                    ui.add_space(4.0);
                    // Filtered indices (original positions for apply_preset),
                    // then snapshot names of the visible rows only.
                    let visible = filter_preset_indices(
                        &state.presets,
                        &state.preset_query,
                        state.preset_category.as_deref(),
                    );
                    let names: Vec<String> = visible
                        .iter()
                        .map(|&i| state.presets[i].name.clone())
                        .collect();
                    if names.is_empty() {
                        ui.label(
                            RichText::new("No presets match")
                                .color(TEXT_MUTED)
                                .size(12.0),
                        );
                    }
                    for (row, &i) in visible.iter().enumerate() {
                        let name = &names[row];
                        let active = *name == state.active_preset;
                        let fill = if active {
                            Color32::from_rgb(0x3A, 0x24, 0x12)
                        } else {
                            PANEL_BG2
                        };
                        // Thumbnail (issue #26 phase 2): lazily load
                        // thumbs/<stem>.png once per preset name.
                        if !state.preset_thumbs_tried.contains(name) {
                            state.preset_thumbs_tried.insert(name.clone());
                            if let Some(tex) = load_thumb_file(name, ui.ctx()) {
                                state.preset_thumbs.insert(name.clone(), tex);
                            }
                        }
                        let btn = egui::Button::new(
                            RichText::new(name.clone())
                                .color(if active {
                                    Color32::from_rgb(0xFF, 0xB0, 0x7A)
                                } else {
                                    TEXT_MAIN
                                })
                                .strong()
                                .size(13.5),
                        )
                        .fill(fill)
                        .corner_radius(CornerRadius::same(8));
                        ui.horizontal(|ui| {
                            if let Some(tex) = state.preset_thumbs.get(name) {
                                ui.add(
                                    egui::Image::from_texture(tex)
                                        .fit_to_exact_size(egui::vec2(52.0, 29.0)),
                                );
                            }
                            if ui.add_sized([ui.available_width(), 30.0], btn).clicked() {
                                // Status stays "Preset applied: {name}" — the
                                // description text in the status bar served no
                                // purpose (user report, v0.8.0 follow-up).
                                state.apply_preset(i);
                            }
                        });
                    }
                    // Active preset description (+ category/tags, issue #26)
                    if let Some(pr) = state.presets.iter().find(|x| x.name == state.active_preset)
                        && !pr.description.is_empty()
                    {
                        ui.add_space(4.0);
                        ui.label(RichText::new(&pr.description).color(TEXT_MUTED).size(12.0));
                        let mut meta = category_label(pr).to_string();
                        if !pr.tags.is_empty() {
                            meta.push_str(" · ");
                            meta.push_str(&pr.tags.join(", "));
                        }
                        ui.label(RichText::new(meta).color(TEXT_MUTED).size(11.0));
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(
                        RichText::new("TRANSPORT")
                            .color(TEXT_MUTED)
                            .size(11.0)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(if state.playing { "Pause" } else { "Play" })
                            .clicked()
                        {
                            state.playing = !state.playing;
                        }
                        if ui.button("Step frame").clicked() {
                            actions.step_once = true;
                        }
                        if ui.button("Reset").clicked() {
                            actions.reset_sim = true;
                        }
                    });
                    // Cache timeline scrubber (issue #23 phase 2):
                    // position-based over the recorded frame indices;
                    // loading pauses playback on the cached frame —
                    // Play/Step then resumes stepping from it.
                    if !state.cache_indices.is_empty() {
                        let last = state.cache_indices.len() - 1;
                        state.cache_scrub_pos = state.cache_scrub_pos.min(last);
                        let mut pos = state.cache_scrub_pos as u32;
                        let mut load_frame: Option<u32> = None;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Cache")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            );
                            if ui.small_button("<").clicked() && pos > 0 {
                                pos -= 1;
                                load_frame =
                                    Some(state.cache_indices[pos as usize]);
                            }
                            let resp =
                                ui.add(Slider::new(&mut pos, 0..=last as u32).text(""));
                            if resp.changed() {
                                load_frame =
                                    Some(state.cache_indices[pos as usize]);
                            }
                            if ui.small_button(">").clicked() && (pos as usize) < last {
                                pos += 1;
                                load_frame =
                                    Some(state.cache_indices[pos as usize]);
                            }
                        });
                        if let Some(frame_idx) = load_frame {
                            state.cache_scrub_pos = pos as usize;
                            state.cache_scrub = frame_idx;
                            state.want_cache_load = true;
                        }
                        let shown = state
                            .cache_loaded_index
                            .map(|i| format!("frame {i} loaded — Step/Play resumes from it"))
                            .unwrap_or_else(|| {
                                format!(
                                    "frame {}",
                                    state.cache_indices[state.cache_scrub_pos]
                                )
                            });
                        ui.label(RichText::new(shown).color(TEXT_MUTED).size(11.0));
                    }
                    slider_f32(
                        ui,
                        "Time scale",
                        &mut state.params.time_scale,
                        (0.0, 4.0),
                        "×",
                    );
                    slider_f32(ui, "Scene FPS", &mut state.params.fps, (12.0, 240.0), "");
                    {
                        let mut loop_on = state.params.loop_frames > 0;
                        if ui
                            .checkbox(
                                &mut loop_on,
                                RichText::new("Loop playback")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            )
                            .changed()
                        {
                            state.params.loop_frames = if loop_on { 120 } else { 0 };
                        }
                        if loop_on {
                            slider_u32(
                                ui,
                                "Loop frames",
                                &mut state.params.loop_frames,
                                (1, 600),
                                " fr",
                            );
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Loop mode")
                                        .color(TEXT_MAIN)
                                        .size(12.5),
                                );
                                egui::ComboBox::from_id_salt("loop_mode")
                                    .selected_text(state.params.loop_mode.label())
                                    .show_ui(ui, |ui| {
                                        for m in LoopMode::ALL {
                                            ui.selectable_value(
                                                &mut state.params.loop_mode,
                                                m,
                                                m.label(),
                                            );
                                        }
                                    });
                            });
                            if state.params.loop_mode == LoopMode::Seamless {
                                slider_u32(
                                    ui,
                                    "Blend frames",
                                    &mut state.params.loop_blend_frames,
                                    (1, 120),
                                    " fr",
                                );
                                ui.label(
                                    RichText::new(
                                        "Crossfades the loop end into the saved \
                                         start state (fields + clocks); frame 0 \
                                         repeats exactly after the first cycle.",
                                    )
                                    .color(TEXT_MUTED)
                                    .size(11.0),
                                );
                            }
                        }
                    }
                    ui.label(
                        RichText::new(format!(
                            "Frame {} · sim time: {:.1} s · grid {}³",
                            perf.sim_frame, perf.sim_time, perf.grid_res
                        ))
                        .color(TEXT_MUTED)
                        .size(12.0),
                    );

                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(
                        RichText::new("EXPORT")
                            .color(TEXT_MUTED)
                            .size(11.0)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    if ui
                        .button(
                            RichText::new(format!(
                                "Save {} snapshot  (S)",
                                state.export_format.short_label()
                            ))
                            .size(13.0),
                        )
                        .clicked()
                    {
                        actions.screenshot = true;
                    }
                    slider_u32(
                        ui,
                        "Seq. frames",
                        &mut state.sequence_frames,
                        (1, 600),
                        " fr",
                    );
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Folder").color(TEXT_MAIN).size(12.5));
                        ui.add(
                            egui::TextEdit::singleline(&mut state.export_dir_name)
                                .desired_width(170.0),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Format").color(TEXT_MAIN).size(12.5));
                        egui::ComboBox::from_id_salt("export_format")
                            .selected_text(state.export_format.label())
                            .show_ui(ui, |ui| {
                                for f in ExportFormat::ALL {
                                    ui.selectable_value(&mut state.export_format, f, f.label());
                                }
                            });
                    });
                    if ui
                        .button(
                            RichText::new(format!(
                                "Render {} sequence",
                                state.export_format.short_label()
                            ))
                            .size(13.0),
                        )
                        .clicked()
                    {
                        actions.export_sequence = true;
                    }
                    if ui
                        .button(RichText::new("Render flipbook").size(13.0))
                        .clicked()
                    {
                        actions.export_flipbook = true;
                    }
                    if ui
                        .button(RichText::new("Export OpenVDB (.vdb)").size(13.0))
                        .clicked()
                    {
                        actions.export_vdb = true;
                    }
                    ui.label(
                        RichText::new("VDB: density/fuel/temperature grids for Blender/Houdini.")
                            .color(TEXT_MUTED)
                            .size(11.0),
                    );
                    // OpenVDB export options (issue #20 phase 1).
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("VDB axis").color(TEXT_MAIN).size(12.5));
                        egui::ComboBox::from_id_salt("vdb_axis")
                            .selected_text(if state.params.vdb_y_up() {
                                "Y-up (Houdini/Maya)"
                            } else {
                                "Blender Z-up"
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut state.params.vdb_axis,
                                    "blender_zup".to_string(),
                                    "Blender Z-up",
                                );
                                ui.selectable_value(
                                    &mut state.params.vdb_axis,
                                    "yup".to_string(),
                                    "Y-up (Houdini/Maya)",
                                );
                            });
                    });
                    ui.checkbox(
                        &mut state.params.vdb_velocity,
                        RichText::new("VDB velocity grids (x/y/z)")
                            .color(TEXT_MAIN)
                            .size(12.5),
                    );
                    slider_f32(
                        ui,
                        "VDB unit scale",
                        &mut state.params.vdb_unit_scale,
                        (0.01, 2.0),
                        " ×",
                    );
                    slider_f32(
                        ui,
                        "VDB threshold",
                        &mut state.params.vdb_threshold,
                        (0.0, 1.0),
                        "",
                    );
                    ui.label(
                        RichText::new("Unit scale 0.01 = centimetres. Threshold zeroes near-empty values (writer stays dense).")
                            .color(TEXT_MUTED)
                            .size(11.0),
                    );
                    // VDB import (issue #20 phase 2): one compact row.
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.vdb_import_path)
                                .desired_width(122.0)
                                .hint_text("file.vdb"),
                        );
                        if ui
                            .button("Import VDB")
                            .on_hover_text(
                                "Restore smoke/fuel/temperature (+velocity) from a Spectrum VDB into the live sim; resets time.",
                            )
                            .clicked()
                        {
                            state.want_import_vdb = true;
                        }
                    });
                    // Snapshot cache (issue #23 phase 1): collapsed by default.
                    egui::CollapsingHeader::new(
                        RichText::new("Cache").color(TEXT_MUTED).size(11.0).strong(),
                    )
                    .id_salt("cache_controls")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.checkbox(
                            &mut state.cache_record,
                            RichText::new("Record while exporting sequence").size(12.0),
                        );
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Dir").color(TEXT_MAIN).size(12.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut state.cache_dir)
                                    .desired_width(132.0),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Max MB").color(TEXT_MAIN).size(12.5));
                            ui.add(
                                egui::DragValue::new(&mut state.cache_max_mb)
                                    .range(16.0..=8192.0)
                                    .speed(8.0),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("RAM MB").color(TEXT_MAIN).size(12.5));
                            ui.add(
                                egui::DragValue::new(&mut state.cache_ram_mb)
                                    .range(1.0..=4096.0)
                                    .speed(8.0),
                            );
                        });
                        if !state.cache_ram_info.is_empty() {
                            ui.label(
                                RichText::new(state.cache_ram_info.clone())
                                    .color(TEXT_MUTED)
                                    .size(11.0),
                            );
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Frame").color(TEXT_MAIN).size(12.5));
                            let max_frame = state.cache_count.saturating_sub(1);
                            ui.add(
                                egui::DragValue::new(&mut state.cache_scrub)
                                    .range(0..=max_frame)
                                    .speed(0.2),
                            );
                            if ui.button("Load").clicked() {
                                state.want_cache_load = true;
                            }
                            if ui.button("Scan").clicked() {
                                match crate::cache::load_manifest(std::path::Path::new(
                                    &state.cache_dir,
                                )) {
                                    Ok(m) => {
                                        state.cache_count = m.frames.len() as u32;
                                        state.cache_indices =
                                            m.frames.iter().map(|f| f.index).collect();
                                        if state.cache_scrub_pos >= state.cache_indices.len() {
                                            state.cache_scrub_pos = state
                                                .cache_indices
                                                .len()
                                                .saturating_sub(1);
                                        }
                                        state.cache_info = format!(
                                            "{} frames · {:.1} MB (cap {:.0} MB)",
                                            m.frames.len(),
                                            m.total_bytes as f32 / (1024.0 * 1024.0),
                                            m.max_bytes as f32 / (1024.0 * 1024.0)
                                        );
                                    }
                                    Err(e) => state.cache_info = e,
                                }
                            }
                        });
                        ui.label(
                            RichText::new(if state.cache_info.is_empty() {
                                "Scan to list cached frames.".to_string()
                            } else {
                                state.cache_info.clone()
                            })
                            .color(TEXT_MUTED)
                            .size(11.0),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.save_name).desired_width(150.0),
                        );
                        if ui.button("Save preset").clicked() {
                            actions.save_preset = Some(state.save_name.clone());
                        }
                    });
                    ui.label(
                        RichText::new("Presets save as JSON files.")
                            .color(TEXT_MUTED)
                            .size(11.0),
                    );
                    // Status text lives in the bottom bar (always
                    // visible) — it used to sit below the fold here.
                });
        });

    // ---------- right inspector ----------
    // show_separator_line(false): egui draws this panel's separator
    // displaced inside the panel (see border draw in the closure).
    egui::Panel::right("inspector")
        .show_separator_line(false)
        .resizable(true)
        .default_size(264.0)
        .min_size(232.0)
        .max_size(352.0)
        .frame(
            egui::Frame::new()
                .fill(PANEL_BG)
                .inner_margin(egui::Margin::symmetric(8, 10)),
        )
        .show(ui, |ui| {
            // Allocated outer edge (clip rect at panel entry), NOT the
            // content rect: the viewport clamp must follow the panel
            // border itself, independent of inner margin/stroke.
            state.inspector_panel_left = ui.clip_rect().min.x;
            // egui's own separator line lands ~26 logical px inside
            // this panel (response-rect path), slicing label text, so
            // it is disabled above and the border is drawn here,
            // exactly on the allocated edge, for the full height.
            let clip = ui.clip_rect();
            let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
            ui.painter().line_segment(
                [
                    egui::pos2(clip.min.x + 0.5, clip.min.y),
                    egui::pos2(clip.min.x + 0.5, clip.max.y),
                ],
                stroke,
            );
            ScrollArea::vertical()
                .id_salt("right_scroll")
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("INSPECTOR")
                            .color(TEXT_MUTED)
                            .size(11.0)
                            .strong(),
                    );

                    // Flipbook inspector-lite (issue #21): preview the
                    // last GUI-exported sheet frame by frame.
                    egui::CollapsingHeader::new(
                        RichText::new("Flipbook preview").strong().color(TEXT_MAIN),
                    )
                    .default_open(true)
                    .show(ui, |ui| {
                        if state.flip_sheet.is_none() {
                            ui.label(
                                RichText::new(
                                    "Export a flipbook (left panel) to preview it here.",
                                )
                                .color(TEXT_MUTED)
                                .size(11.0),
                            );
                            return;
                        }
                        let (frames, fps, frame_w, frame_h, cols, total_w) = {
                            let s = state.flip_sheet.as_ref().unwrap();
                            (s.frames, s.fps, s.frame_w, s.frame_h, s.cols, s.total_w)
                        };
                        if frames == 0 {
                            return;
                        }
                        if state.flip_frame >= frames {
                            state.flip_frame = 0;
                        }
                        if state.flip_playing {
                            let fps_eff = if fps.is_finite() && fps > 0.0 { fps } else { 60.0 };
                            state.flip_accum += ui.input(|i| i.predicted_dt);
                            let step = 1.0 / fps_eff;
                            while state.flip_accum >= step {
                                state.flip_accum -= step;
                                state.flip_frame = (state.flip_frame + 1) % frames;
                            }
                        }
                        ui.horizontal(|ui| {
                            let label = if state.flip_playing { "Pause" } else { "Play" };
                            if ui.button(label).clicked() {
                                state.flip_playing = !state.flip_playing;
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} / {} · {:.0} fps",
                                    state.flip_frame + 1,
                                    frames,
                                    fps
                                ))
                                .color(TEXT_MUTED)
                                .size(12.0),
                            );
                        });
                        slider_u32(
                            ui,
                            "Frame",
                            &mut state.flip_frame,
                            (0, frames.saturating_sub(1)),
                            "",
                        );
                        // Upload a downsampled tile only when the shown
                        // frame changes (stored handle; fresh load_texture
                        // per change frees the previous one on drop).
                        if state.flip_shown_frame != Some(state.flip_frame)
                            || state.flip_texture.is_none()
                        {
                            let mut crop: Vec<u8> = Vec::new();
                            let cropped = {
                                let s = state.flip_sheet.as_ref().unwrap();
                                crate::flipbook_crop(
                                    &s.rgba,
                                    total_w,
                                    frame_w,
                                    frame_h,
                                    cols,
                                    state.flip_frame,
                                    &mut crop,
                                )
                            };
                            if cropped.is_ok() {
                                // Downsample to <=512px for preview (also
                                // stays safely under egui's texture limit).
                                let scale = ((frame_w.max(frame_h) as f32) / 512.0)
                                    .ceil()
                                    .max(1.0) as u32;
                                let tw = frame_w.div_ceil(scale);
                                let th = frame_h.div_ceil(scale);
                                let mut small = vec![0u8; tw as usize * th as usize * 4];
                                for y in 0..th {
                                    for x in 0..tw {
                                        let sx = (x * scale).min(frame_w - 1) as usize;
                                        let sy = (y * scale).min(frame_h - 1) as usize;
                                        let si = (sy * frame_w as usize + sx) * 4;
                                        let di = (y as usize * tw as usize + x as usize) * 4;
                                        small[di..di + 4]
                                            .copy_from_slice(&crop[si..si + 4]);
                                    }
                                }
                                state.flip_texture = Some(ui.ctx().load_texture(
                                    "flipbook_preview",
                                    egui::ColorImage::from_rgba_unmultiplied(
                                        [tw as usize, th as usize],
                                        &small,
                                    ),
                                    egui::TextureOptions::LINEAR,
                                ));
                                state.flip_shown_frame = Some(state.flip_frame);
                            }
                        }
                        if let Some(tex) = &state.flip_texture {
                            ui.add(
                                egui::Image::from_texture(tex)
                                    .max_width(ui.available_width()),
                            );
                        }
                    });

                    let cur_frame = perf.sim_frame.min(u32::MAX as u64) as u32;

                    egui::CollapsingHeader::new(
                        RichText::new("Simulation").strong().color(TEXT_MAIN),
                    )
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Grid resolution").color(TEXT_MAIN).size(12.5));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                egui::ComboBox::from_id_salt("grid_res")
                                    .selected_text(format!("{}³", state.params.grid_res))
                                    .show_ui(ui, |ui| {
                                        for r in [48u32, 64, 80, 96, 128, 160, 192, 256] {
                                            ui.selectable_value(
                                                &mut state.params.grid_res,
                                                r,
                                                format!("{r}³"),
                                            );
                                        }
                                    });
                            });
                        });
                        ui.label(
                            RichText::new("Changing resolution reallocates and resets the sim.")
                                .color(TEXT_MUTED)
                                .size(11.0),
                        );
                        slider_f32(
                            ui,
                            "Domain size",
                            &mut state.params.domain_size,
                            (DOMAIN_MIN, DOMAIN_MAX),
                            "",
                        );
                        ui.label(
                            RichText::new(
                                "Cubic domain edge (floor at y=0). Resizing resets \
                                 the sim; object positions are absolute world units \
                                 and are not rescaled.",
                            )
                            .color(TEXT_MUTED)
                            .size(11.0),
                        );
                        // Per-face boundaries (issue #10): Wall = legacy
                        // soft wall; Open lets flow leave (Dirichlet
                        // pressure + exit sponge); Reflect mirrors.
                        {
                            let face_names = [
                                "X- face", "X+ face", "Floor (Y-)", "Ceiling (Y+)", "Z- face",
                                "Z+ face",
                            ];
                            for (fi, name) in face_names.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(*name)
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    egui::ComboBox::from_id_salt(format!("domain_face_{fi}"))
                                        .selected_text(state.params.domain_faces[fi].label())
                                        .show_ui(ui, |ui| {
                                            for m in DomainFace::ALL {
                                                ui.selectable_value(
                                                    &mut state.params.domain_faces[fi],
                                                    m,
                                                    m.label(),
                                                );
                                            }
                                        });
                                });
                            }
                            if state.params.bc_active() {
                                ui.label(
                                    RichText::new(
                                        "Non-Wall faces engage the boundary pass set \
                                         (pressure is re-zeroed on toggle).",
                                    )
                                    .color(TEXT_MUTED)
                                    .size(11.0),
                                );
                            }
                        }
                        if state.params.grid_res >= 128 {
                            // 7 field textures (vel×2, scalars×2, pressure×2, div)
                            // of res^3 × 8 bytes (rgba16float).
                            let mb = (state.params.grid_res as f64).powi(3) * 56.0 / 1e6;
                            let warn = format!(
                                "⚠ {}³ ≈ {:.0} MB of field VRAM; sim cost rises ~8× per doubling. 256³ needs a high-end GPU.",
                                state.params.grid_res, mb
                            );
                            ui.label(RichText::new(warn).color(ACCENT).size(11.0));
                        }
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Noise seed")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            );
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut state.seed_input)
                                    .desired_width(110.0)
                                    .hint_text("0 = legacy default"),
                            );
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if resp.lost_focus() || (enter && resp.has_focus()) {
                                match state.seed_input.trim().parse::<u32>() {
                                    Ok(s) => {
                                        state.params.seed = s;
                                        state.seed_input = s.to_string();
                                    }
                                    Err(_) => {
                                        state.status = "Seed must be a whole number \
                                                      (0..=4294967295); reverted"
                                            .into();
                                        state.seed_input =
                                            state.params.seed.to_string();
                                    }
                                }
                            }
                        });
                        ui.label(
                            RichText::new(
                                "Enter applies: regenerates turbulence/detail \
                                 noise and resets the sim.",
                            )
                            .color(TEXT_MUTED)
                            .size(11.0),
                        );
                        slider_u32(
                            ui,
                            "Substeps / frame",
                            &mut state.params.substeps,
                            (1, 8),
                            "",
                        );
                        slider_u32(
                            ui,
                            "Pressure iterations",
                            &mut state.params.pressure_iters,
                            (0, 24),
                            "",
                        );
                        slider_f32(ui, "Buoyancy", &mut state.params.buoyancy, (0.0, 16.0), "");
                        slider_f32(ui, "Vorticity", &mut state.params.vorticity, (0.0, 6.0), "");
                        slider_f32(ui, "Drag", &mut state.params.drag, (0.0, 1.0), " /s");
                        slider_f32(
                            ui,
                            "Turbulence",
                            &mut state.params.turbulence,
                            (0.0, 4.0),
                            "",
                        );
                        slider_f32(
                            ui,
                            "Turbulence scale",
                            &mut state.params.turbulence_scale,
                            (0.2, 12.0),
                            "",
                        );
                        slider_f32(
                            ui,
                            "Turbulence speed",
                            &mut state.params.turbulence_speed,
                            (0.0, 2.0),
                            "",
                        );
                        slider_f32(ui, "Wind X", &mut state.params.wind[0], (-6.0, 6.0), "");
                        slider_f32(ui, "Wind Y", &mut state.params.wind[1], (-6.0, 6.0), "");
                        slider_f32(ui, "Wind Z", &mut state.params.wind[2], (-6.0, 6.0), "");
                        slider_f32(
                            ui,
                            "Smoke dissip.",
                            &mut state.params.smoke_dissipation,
                            (0.0, 1.2),
                            " /s",
                        );
                        slider_f32(
                            ui,
                            "Fuel dissipation",
                            &mut state.params.fuel_dissipation,
                            (0.0, 1.5),
                            " /s",
                        );
                        slider_f32(
                            ui,
                            "Temp. cooling",
                            &mut state.params.temp_cooling,
                            (0.0, 6.0),
                            " /s",
                        );
                    });

                    egui::CollapsingHeader::new(
                        RichText::new(format!("Animation ({})", state.params.tracks.len()))
                            .strong()
                            .color(TEXT_MAIN),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "Keyframe any scalar parameter. Values are evaluated \
                                 per frame from sim_frame; empty tracks keep the static \
                                 slider value. K buttons on Rate and Flame intensity add \
                                 a key at the current frame.",
                            )
                            .color(TEXT_MUTED)
                            .size(11.0),
                        );
                        let fields = state.params.animatable_fields();
                        if !fields.iter().any(|f| f == &state.anim_field) {
                            state.anim_field = fields
                                .first()
                                .cloned()
                                .unwrap_or_else(|| "flame_intensity".to_string());
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("Field")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            );
                            egui::ComboBox::from_id_salt("anim_field")
                                .selected_text(state.anim_field.clone())
                                .show_ui(ui, |ui| {
                                    for f in &fields {
                                        ui.selectable_value(
                                            &mut state.anim_field,
                                            f.clone(),
                                            f,
                                        );
                                    }
                                });
                            if ui
                                .button(format!("Add key @ {cur_frame}"))
                                .on_hover_text(
                                    "Adds/replaces a linear key with the current base value",
                                )
                                .clicked()
                                && let Some(v) = state.params.field_value(&state.anim_field)
                            {
                                state.params.add_key(&state.anim_field, cur_frame, v);
                            }
                        });
                        let eval = state.params.evaluated_at(cur_frame as f32);
                        if let Some(v) = eval.field_value(&state.anim_field) {
                            ui.label(
                                RichText::new(format!(
                                    "At frame {cur_frame}: {:.4}",
                                    v
                                ))
                                .color(ACCENT)
                                .size(11.5),
                            );
                        }

                        let mut remove_track: Option<usize> = None;
                        let mut any_changed = false;
                        for ti in 0..state.params.tracks.len() {
                            let field = state.params.tracks[ti].field.clone();
                            let base = state.params.field_value(&field);
                            let mut changed = false;
                            ui.group(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&field)
                                            .strong()
                                            .color(TEXT_MAIN)
                                            .size(12.0),
                                    );
                                    if let Some(b) = base {
                                        ui.label(
                                            RichText::new(format!("static {b:.3}"))
                                                .color(TEXT_MUTED)
                                                .size(11.0),
                                        );
                                    }
                                    if ui
                                        .small_button("Key")
                                        .on_hover_text(format!(
                                            "Add/replace key at frame {cur_frame}"
                                        ))
                                        .clicked()
                                        && let Some(b) = base
                                    {
                                        queue_anim_key(ui, field.clone(), b);
                                    }
                                    if ui.small_button("Remove track").clicked() {
                                        remove_track = Some(ti);
                                    }
                                });
                                let track = &mut state.params.tracks[ti];
                                let mut remove_key: Option<usize> = None;
                                for ki in 0..track.keys.len() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new("Frame")
                                                .color(TEXT_MUTED)
                                                .size(11.0),
                                        );
                                        changed |= ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut track.keys[ki].frame,
                                                )
                                                .range(0..=99999)
                                                .speed(1.0),
                                            )
                                            .changed();
                                        ui.label(
                                            RichText::new("Value")
                                                .color(TEXT_MUTED)
                                                .size(11.0),
                                        );
                                        changed |= ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut track.keys[ki].value,
                                                )
                                                .speed(0.01),
                                            )
                                            .changed();
                                        changed |= egui::ComboBox::from_id_salt((
                                            "key_interp", ti, ki,
                                        ))
                                        .selected_text(track.keys[ki].interp.label())
                                        .show_ui(ui, |ui| {
                                            let mut ch = false;
                                            for m in KeyInterp::ALL {
                                                ch |= ui
                                                    .selectable_value(
                                                        &mut track.keys[ki].interp,
                                                        m,
                                                        m.label(),
                                                    )
                                                    .changed();
                                            }
                                            ch
                                        })
                                        .inner
                                        .unwrap_or(false);
                                        if ui.small_button("x").clicked() {
                                            remove_key = Some(ki);
                                        }
                                    });
                                }
                                if let Some(ki) = remove_key {
                                    track.keys.remove(ki);
                                    changed = true;
                                }
                            });
                            if changed {
                                any_changed = true;
                            }
                        }
                        if let Some(ti) = remove_track {
                            state.params.tracks.remove(ti);
                            any_changed = true;
                        }
                        if any_changed {
                            state.params.clamp();
                        }
                    });

                    egui::CollapsingHeader::new(RichText::new("Fire").strong().color(TEXT_MAIN))
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Palette").color(TEXT_MAIN).size(12.5));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    egui::ComboBox::from_id_salt("palette")
                                        .selected_text(
                                            PALETTES[state.params.fire_palette.min(4) as usize],
                                        )
                                        .show_ui(ui, |ui| {
                                            for (i, name) in PALETTES.iter().enumerate() {
                                                ui.selectable_value(
                                                    &mut state.params.fire_palette,
                                                    i as u32,
                                                    *name,
                                                );
                                            }
                                        });
                                });
                            });
                            if state.params.fire_palette == 4 {
                                let labels = ["Coolest", "Cool", "Mid", "Hot", "Hottest"];
                                for (i, lab) in labels.iter().enumerate() {
                                    color_row(ui, lab, &mut state.params.custom_fire_colors[i]);
                                }
                            }
                            slider_f32_keyed(
                                ui,
                                "Flame intensity",
                                &mut state.params.flame_intensity,
                                (0.0, 8.0),
                                "",
                                "flame_intensity",
                            );
                            slider_f32(
                                ui,
                                "Flame bias",
                                &mut state.params.flame_bias,
                                (-0.6, 0.9),
                                "",
                            );
                            slider_f32(
                                ui,
                                "Flame threshold",
                                &mut state.params.flame_threshold,
                                (0.0, 0.9),
                                "",
                            );
                            slider_f32(
                                ui,
                                "Burn rate",
                                &mut state.params.burn_rate,
                                (0.0, 6.0),
                                " /s",
                            );
                            slider_f32(
                                ui,
                                "Heat release",
                                &mut state.params.heat_release,
                                (0.0, 8.0),
                                "",
                            );
                            slider_f32(
                                ui,
                                "Smoke yield",
                                &mut state.params.smoke_yield,
                                (0.0, 3.0),
                                "",
                            );
                        });

                    egui::CollapsingHeader::new(RichText::new("Smoke").strong().color(TEXT_MAIN))
                        .default_open(true)
                        .show(ui, |ui| {
                            slider_f32(
                                ui,
                                "Smoke density",
                                &mut state.params.smoke_density,
                                (0.0, 5.0),
                                "",
                            );
                            color_row(ui, "Smoke colour", &mut state.params.smoke_color);
                            // Colored smoke (issue #25): advect each
                            // emitter's Smoke tint (per-emitter panel)
                            // with the plume and multiply it in here.
                            ui.checkbox(
                                &mut state.params.colored_smoke,
                                RichText::new("Colored smoke (per-emitter tint)")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            );
                            slider_f32(
                                ui,
                                "Flame lights smoke",
                                &mut state.params.smoke_flame_light,
                                (0.0, 4.0),
                                "",
                            );
                            slider_f32(
                                ui,
                                "Ambient light",
                                &mut state.params.ambient_light,
                                (0.0, 2.0),
                                "",
                            );
                            slider_f32(
                                ui,
                                "Sun light",
                                &mut state.params.sun_light,
                                (0.0, 3.0),
                                "",
                            );
                            slider_f32(ui, "Sun dir X", &mut state.params.sun_direction[0], (-1.0, 1.0), "");
                            slider_f32(ui, "Sun dir Y", &mut state.params.sun_direction[1], (-1.0, 1.0), "");
                            slider_f32(ui, "Sun dir Z", &mut state.params.sun_direction[2], (-1.0, 1.0), "");
                            slider_f32(
                                ui,
                                "Self-shadow",
                                &mut state.params.smoke_shadow,
                                (0.0, 1.0),
                                "",
                            );
                            slider_f32(
                                ui,
                                "Detail erosion",
                                &mut state.params.detail,
                                (0.0, 1.0),
                                "",
                            );
                            slider_f32(
                                ui,
                                "Detail scale",
                                &mut state.params.detail_scale,
                                (0.5, 6.0),
                                "",
                            );
                        });

                    egui::CollapsingHeader::new(RichText::new("Render").strong().color(TEXT_MAIN))
                        .default_open(true)
                        .show(ui, |ui| {
                            slider_u32(
                                ui,
                                "Raymarch steps",
                                &mut state.params.raymarch_steps,
                                (16, 384),
                                "",
                            );
                            slider_f32(ui, "Exposure", &mut state.params.exposure, (0.05, 4.0), "");
                            slider_f32(
                                ui,
                                "Camera FOV",
                                &mut state.params.camera_fov_deg,
                                (10.0, 120.0),
                                "°",
                            );
                            // Render pass + channel packing (issue #16):
                            // pack overrides the pass when active.
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Render pass")
                                        .color(TEXT_MAIN)
                                        .size(12.5),
                                );
                                egui::ComboBox::from_id_salt("render_pass")
                                    .selected_text(pass_label(&state.params.render_pass))
                                    .show_ui(ui, |ui| {
                                        for p in crate::params::RENDER_PASSES {
                                            ui.selectable_value(
                                                &mut state.params.render_pass,
                                                p.to_string(),
                                                pass_label(p),
                                            );
                                        }
                                    });
                            });
                            while state.params.pass_pack.len() < 4 {
                                state.params.pass_pack.push("off".to_string());
                            }
                            for (i, ch) in ["R", "G", "B", "A"].iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("Pack {ch}"))
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    egui::ComboBox::from_id_salt(format!("pass_pack_{i}"))
                                        .selected_text(pass_label(
                                            &state.params.pass_pack[i].clone(),
                                        ))
                                        .show_ui(ui, |ui| {
                                            for c in crate::params::PASS_CHANNELS {
                                                ui.selectable_value(
                                                    &mut state.params.pass_pack[i],
                                                    c.to_string(),
                                                    pass_label(c),
                                                );
                                            }
                                        });
                                });
                            }
                            while state.params.pass_pack.last().is_some_and(|c| c == "off") {
                                state.params.pass_pack.pop();
                            }
                            ui.label(
                                RichText::new("Scalar passes/packed channels are raw 0..1 (no tonemap); packing overrides the pass. All off = beauty.")
                                    .color(TEXT_MUTED)
                                    .size(11.0),
                            );
                            // Camera file import/export (issue #19 phase 2):
                            // direct IO in draw — camera + params in scope.
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.camera_path)
                                        .desired_width(150.0)
                                        .hint_text("camera.json"),
                                );
                            });
                            ui.horizontal(|ui| {
                                let path = std::path::PathBuf::from(&state.camera_path);
                                if ui.button("Import camera").clicked() {
                                    match crate::camera::CameraFile::load(&path) {
                                        Ok(f) => {
                                            f.apply_to_rig(camera, true);
                                            if let Some(fov) = f.fov_deg {
                                                state.params.camera_fov_deg =
                                                    fov.clamp(10.0, 120.0);
                                            }
                                            state.status = format!(
                                                "Camera imported: {}",
                                                path.display()
                                            );
                                        }
                                        Err(e) => {
                                            state.status = format!(
                                                "Camera import failed: {e}"
                                            );
                                        }
                                    }
                                }
                                if ui.button("Export camera").clicked() {
                                    let f = crate::camera::CameraFile::from_rig(
                                        camera,
                                        state.params.camera_fov_deg,
                                    );
                                    match f.save(&path) {
                                        Ok(()) => {
                                            state.status = format!(
                                                "Camera exported: {}",
                                                path.display()
                                            );
                                        }
                                        Err(e) => {
                                            state.status = format!(
                                                "Camera export failed: {e}"
                                            );
                                        }
                                    }
                                }
                            });
                            // Backplate reference image (issue #19
                            // phase 3): letterboxed under the volume.
                            ui.checkbox(
                                &mut state.backplate_enabled,
                                RichText::new("Backplate (reference image under volume)")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            );
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Plate").color(TEXT_MAIN).size(12.5),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.backplate_path)
                                        .desired_width(140.0)
                                        .hint_text("backplate.png"),
                                );
                            });
                            slider_f32(
                                ui,
                                "Resolution scale",
                                &mut state.params.resolution_scale,
                                (0.25, 2.5),
                                "×",
                            );
                            {
                                // Show the EFFECTIVE size (issue #28): when
                                // auto-quality has traded scale, the slider
                                // value would overstate the real render size.
                                let ppp = ui.ctx().pixels_per_point();
                                let ew = (state.viewport_rect.width() * ppp * perf.effective_scale) as u32;
                                let eh = (state.viewport_rect.height() * ppp * perf.effective_scale) as u32;
                                let reduced_note = if perf.auto_quality_active
                                    && perf.effective_scale < state.params.resolution_scale - 0.01
                                {
                                    format!(
                                        " (auto-quality reduced from {:.2}×)",
                                        state.params.resolution_scale
                                    )
                                } else {
                                    String::new()
                                };
                                if ew > 4096 || eh > 4096 {
                                    ui.label(
                                        RichText::new(format!(
                                            "⚠ Rendering at ≈{ew}×{eh} px (>4096){reduced_note}: high-end GPUs only, expect slow frames."
                                        ))
                                        .color(ACCENT)
                                        .size(11.0),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(format!(
                                            "Rendering at ≈{ew}×{eh} px{reduced_note}"
                                        ))
                                        .color(TEXT_MUTED)
                                        .size(11.0),
                                    );
                                }
                            }
                            color_row(ui, "Background", &mut state.params.background);
                            ui.checkbox(
                                &mut state.params.transparent_background,
                                RichText::new("Transparent background (export alpha)")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            );
                            ui.checkbox(
                                &mut state.params.show_floor,
                                RichText::new("Studio floor").color(TEXT_MAIN).size(12.5),
                            );
                            ui.checkbox(
                                &mut state.params.show_bounds,
                                RichText::new("Domain bounds").color(TEXT_MAIN).size(12.5),
                            );
                            ui.checkbox(
                                &mut state.params.show_object_outlines,
                                RichText::new("Object outlines (viewport only)")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            );
                            ui.checkbox(
                                &mut state.params.auto_quality,
                                RichText::new("Auto quality (adaptive steps & scale)")
                                    .color(TEXT_MAIN)
                                    .size(12.5),
                            );
                        });

                    // Domain-relative slider ranges (issue #32) for the
                    // object sections below; captured after the
                    // Simulation section processed this frame's slider.
                    let domain = state.params.domain();
                    let fps = state.params.fps;

                    // Emitters (need &mut access to the vec; borrow carefully)
                    let mut remove_idx: Option<usize> = None;
                    egui::CollapsingHeader::new(
                        RichText::new(format!("Emitters ({})", state.params.emitters.len()))
                            .strong()
                            .color(TEXT_MAIN),
                    )
                    .default_open(true)
                    .show(ui, |ui| {
                        let mut changed = false;
                        for (i, e) in state.params.emitters.iter_mut().enumerate() {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut e.enabled,
                                        RichText::new(format!("Emitter {}", i + 1))
                                            .strong()
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Remove").clicked() {
                                            remove_idx = Some(i);
                                        }
                                    });
                                });
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Shape")
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    egui::ComboBox::from_id_salt(format!(
                                        "emitter_shape_{i}"
                                    ))
                                    .selected_text(e.shape.label())
                                    .show_ui(ui, |ui| {
                                        for s in EmitterShape::ALL {
                                            ui.selectable_value(
                                                &mut e.shape,
                                                s,
                                                s.label(),
                                            );
                                        }
                                    });
                                });
                                if matches!(
                                    e.shape,
                                    EmitterShape::Box
                                        | EmitterShape::Cylinder
                                        | EmitterShape::Capsule
                                ) {
                                    slider_f32(ui, "Height", &mut e.height, (0.1, 4.0), "");
                                }
                                slider_f32(
                                    ui,
                                    "Position X",
                                    &mut e.position[0],
                                    (0.0, domain),
                                    "",
                                );
                                slider_f32(
                                    ui,
                                    "Position Z",
                                    &mut e.position[2],
                                    (0.0, domain),
                                    "",
                                );
                                slider_f32(ui, "Base height Y", &mut e.position[1], (0.0, 2.0), "");
                                slider_f32(ui, "Radius", &mut e.radius, (0.05, 3.5), "");
                                slider_f32_keyed(
                                    ui,
                                    "Rate",
                                    &mut e.rate,
                                    (0.0, 5.0),
                                    "×",
                                    &format!("emitter{i}.rate"),
                                );
                                slider_f32(ui, "Fuel", &mut e.fuel, (0.0, 12.0), "");
                                slider_f32(ui, "Smoke", &mut e.smoke, (0.0, 12.0), "");
                                // Issue #25: tint multiplier on the global
                                // smoke colour (only with Colored smoke on).
                                color_row(ui, "Smoke tint", &mut e.smoke_color);
                                slider_f32(ui, "Temperature", &mut e.temp, (0.0, 1.5), "");
                                slider_f32(ui, "Swirl", &mut e.swirl, (0.0, 8.0), "");

                                // Issue #8: keyed animation path. A path
                                // overrides Position X/Z/Y above; the
                                // inherited velocity is injected into the flow.
                                ui.collapsing(
                                    format!("Animation path ({} keys)", e.path.len()),
                                    |ui| {
                                        ui.label(
                                            RichText::new(
                                                "Non-empty path overrides the static \
                                                 Position sliders. Catmull-Rom between \
                                                 keys; path velocity is injected by \
                                                 the inherit factor.",
                                            )
                                            .color(TEXT_MUTED)
                                            .size(11.0),
                                        );
                                        let mut remove_key: Option<usize> = None;
                                        for (ki, k) in e.path.iter_mut().enumerate() {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new("F")
                                                        .color(TEXT_MUTED)
                                                        .size(11.0),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut k.frame)
                                                        .range(0..=99999)
                                                        .speed(1.0),
                                                );
                                                for (ai, axis) in
                                                    ["X", "Y", "Z"].iter().enumerate()
                                                {
                                                    ui.label(
                                                        RichText::new(*axis)
                                                            .color(TEXT_MUTED)
                                                            .size(11.0),
                                                    );
                                                    ui.add(
                                                        egui::DragValue::new(
                                                            &mut k.position[ai],
                                                        )
                                                        .speed(0.02)
                                                        .range(-1.0..=domain + 1.0),
                                                    );
                                                }
                                                if ui.small_button("x").clicked() {
                                                    remove_key = Some(ki);
                                                }
                                            });
                                        }
                                        if let Some(ki) = remove_key {
                                            e.path.remove(ki);
                                        }
                                        ui.horizontal(|ui| {
                                            if ui
                                                .button(format!("Add key @ {cur_frame}"))
                                                .clicked()
                                            {
                                                let pos = e
                                                    .sample_path(cur_frame as f32, fps)
                                                    .map(|(p, _)| p)
                                                    .unwrap_or(e.position);
                                                e.path.push(PathKey {
                                                    frame: cur_frame,
                                                    position: pos,
                                                });
                                            }
                                            if !e.path.is_empty()
                                                && ui.button("Clear path").clicked()
                                            {
                                                e.path.clear();
                                            }
                                        });
                                        slider_f32(
                                            ui,
                                            "Inherit velocity",
                                            &mut e.path_inherit_velocity,
                                            (0.0, 4.0),
                                            "A-",
                                        );
                                        e.path.sort_by_key(|k| k.frame);
                                    },
                                );
                            });
                            changed = true;
                        }
                        _ = changed;
                        ui.horizontal(|ui| {
                            if ui.button("Add emitter").clicked()
                                && state.params.emitters.len() < MAX_EMITTERS
                            {
                                let c = domain * 0.5;
                                state.params.emitters.push(crate::params::Emitter::new(
                                    [c + 1.0, 0.15, c - 0.7],
                                    0.6,
                                    1.0,
                                    2.0,
                                    1.0,
                                    1.0,
                                    0.6,
                                ));
                            }
                            if ui.button("Centre all").clicked() {
                                for e in &mut state.params.emitters {
                                    e.position = [domain * 0.5, 0.15, domain * 0.5];
                                }
                            }
                        });
                    });
                    if let Some(i) = remove_idx
                        && state.params.emitters.len() > 1
                        && i < state.params.emitters.len()
                    {
                        state.params.emitters.remove(i);
                    }

                    // Forces (issue #9; empty list = stock behaviour)
                    let mut remove_force_idx: Option<usize> = None;
                    egui::CollapsingHeader::new(
                        RichText::new(format!("Forces ({})", state.params.forces.len()))
                            .strong()
                            .color(TEXT_MAIN),
                    )
                    .default_open(true)
                    .show(ui, |ui| {
                        for (i, f) in state.params.forces.iter_mut().enumerate() {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut f.enabled,
                                        RichText::new(format!("Force {}", i + 1))
                                            .strong()
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if ui.small_button("Remove").clicked() {
                                                remove_force_idx = Some(i);
                                            }
                                        },
                                    );
                                });
                                let prev_kind = f.kind;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Type")
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    egui::ComboBox::from_id_salt(format!("force_type_{i}"))
                                        .selected_text(f.kind.label())
                                        .show_ui(ui, |ui| {
                                            for k in ForceKind::ALL {
                                                ui.selectable_value(&mut f.kind, k, k.label());
                                            }
                                        });
                                });
                                // A fresh Line with ~zero half-length is a
                                // point jet — give it a usable segment.
                                if prev_kind != ForceKind::Line
                                    && f.kind == ForceKind::Line
                                    && f.axial_half_len < 0.5
                                {
                                    f.axial_half_len = 2.0;
                                }
                                slider_f32(ui, "Position X", &mut f.position[0], (0.0, domain), "");
                                slider_f32(ui, "Position Y", &mut f.position[1], (0.0, domain), "");
                                slider_f32(ui, "Position Z", &mut f.position[2], (0.0, domain), "");
                                slider_f32(ui, "Radius", &mut f.radius, (0.05, 4.0), "");
                                slider_f32(ui, "Strength", &mut f.strength, (-80.0, 80.0), "");
                                ui.label(
                                    RichText::new(
                                        "Point: + repel / − attract (fights the pressure projection — bending a plume takes |60+|) · Vortex: + CCW about axis / − CW (typical 1–4) · Line: + along direction / − against (typical 2–10)",
                                    )
                                    .color(TEXT_MUTED)
                                    .size(11.0),
                                );
                                if f.kind == ForceKind::Vortex || f.kind == ForceKind::Line {
                                    let (ax, ay, az, len_label) = if f.kind == ForceKind::Line {
                                        (
                                            "Direction X",
                                            "Direction Y",
                                            "Direction Z",
                                            "Half-length (segment = 2x)",
                                        )
                                    } else {
                                        ("Axis X", "Axis Y", "Axis Z", "Axial half-length (0 = infinite)")
                                    };
                                    slider_f32(ui, ax, &mut f.axis[0], (-1.0, 1.0), "");
                                    slider_f32(ui, ay, &mut f.axis[1], (-1.0, 1.0), "");
                                    slider_f32(ui, az, &mut f.axis[2], (-1.0, 1.0), "");
                                    slider_f32(
                                        ui,
                                        len_label,
                                        &mut f.axial_half_len,
                                        (0.0, 8.0),
                                        "",
                                    );
                                }
                            });
                        }
                        if ui.button("Add force").clicked()
                            && state.params.forces.len() < MAX_FORCES
                        {
                            state.params.forces.push(crate::params::ForceObject::new(
                                ForceKind::Point,
                                [domain * 0.5, domain * 0.5625, domain * 0.5],
                                1.5,
                                -20.0,
                            ));
                        }
                    });
                    if let Some(i) = remove_force_idx
                        && i < state.params.forces.len()
                    {
                        state.params.forces.remove(i);
                    }

                    // Colliders (issue #10; empty list = stock behaviour)
                    let mut remove_collider_idx: Option<usize> = None;
                    egui::CollapsingHeader::new(
                        RichText::new(format!("Colliders ({})", state.params.colliders.len()))
                            .strong()
                            .color(TEXT_MAIN),
                    )
                    .default_open(true)
                    .show(ui, |ui| {
                        for (i, c) in state.params.colliders.iter_mut().enumerate() {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut c.enabled,
                                        RichText::new(format!("Collider {}", i + 1))
                                            .strong()
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if ui.small_button("Remove").clicked() {
                                                remove_collider_idx = Some(i);
                                            }
                                        },
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Type")
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    egui::ComboBox::from_id_salt(format!("collider_type_{i}"))
                                        .selected_text(c.kind.label())
                                        .show_ui(ui, |ui| {
                                            for k in ColliderKind::ALL {
                                                ui.selectable_value(&mut c.kind, k, k.label());
                                            }
                                        });
                                });
                                slider_f32(ui, "Position X", &mut c.position[0], (-2.0, domain + 2.0), "");
                                slider_f32(ui, "Position Y", &mut c.position[1], (-2.0, domain + 2.0), "");
                                slider_f32(ui, "Position Z", &mut c.position[2], (-2.0, domain + 2.0), "");
                                match c.kind {
                                    ColliderKind::Sphere => {
                                        slider_f32(ui, "Radius", &mut c.radius, (0.05, 4.0), "");
                                    }
                                    ColliderKind::Box => {
                                        slider_f32(ui, "Size X", &mut c.size[0], (0.1, 8.0), "");
                                        slider_f32(ui, "Size Y", &mut c.size[1], (0.1, 8.0), "");
                                        slider_f32(ui, "Size Z", &mut c.size[2], (0.1, 8.0), "");
                                    }
                                    ColliderKind::Plane => {
                                        slider_f32(ui, "Normal X", &mut c.normal[0], (-1.0, 1.0), "");
                                        slider_f32(ui, "Normal Y", &mut c.normal[1], (-1.0, 1.0), "");
                                        slider_f32(ui, "Normal Z", &mut c.normal[2], (-1.0, 1.0), "");
                                        ui.label(
                                            RichText::new(
                                                "Solid is behind the normal (opposite side)",
                                            )
                                            .color(TEXT_MUTED)
                                            .size(11.0),
                                        );
                                    }
                                }
                                slider_f32(ui, "Friction", &mut c.friction, (0.0, 1.0), "");
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut c.subtract_smoke,
                                        RichText::new("Subtract smoke")
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    ui.checkbox(
                                        &mut c.subtract_flame,
                                        RichText::new("Subtract flame")
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                });
                                if c.subtract_smoke || c.subtract_flame {
                                    ui.label(
                                        RichText::new(
                                            "Non-solid absorber: flow passes through, \
                                             flagged channels are removed on contact \
                                             (2-cell band); don't overlap emitters",
                                        )
                                        .color(TEXT_MUTED)
                                        .size(11.0),
                                    );
                                }
                            });
                        }
                        if ui.button("Add collider").clicked()
                            && state.params.colliders.len() < MAX_COLLIDERS
                        {
                            state.params.colliders.push(crate::params::Collider::default());
                        }
                    });
                    if let Some(i) = remove_collider_idx
                        && i < state.params.colliders.len()
                    {
                        state.params.colliders.remove(i);
                    }

                    // Explosions (issue #35; empty = stock behaviour).
                    // Collapsed by default: zero panel noise when unused.
                    let mut remove_explosion_idx: Option<usize> = None;
                    egui::CollapsingHeader::new(
                        RichText::new(format!(
                            "Explosions ({})",
                            state.params.explosions.len()
                        ))
                        .strong()
                        .color(TEXT_MAIN),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        for (i, e) in state.params.explosions.iter_mut().enumerate() {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut e.enabled,
                                        RichText::new(format!("Explosion {}", i + 1))
                                            .strong()
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if ui.small_button("Remove").clicked() {
                                                remove_explosion_idx = Some(i);
                                            }
                                        },
                                    );
                                });
                                slider_f32(
                                    ui,
                                    "Position X",
                                    &mut e.position[0],
                                    (-1.0, domain + 1.0),
                                    "",
                                );
                                slider_f32(ui, "Position Y", &mut e.position[1], (0.0, domain), "");
                                slider_f32(
                                    ui,
                                    "Position Z",
                                    &mut e.position[2],
                                    (-1.0, domain + 1.0),
                                    "",
                                );
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Ignition frame")
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if ui.small_button("Ignite now").clicked() {
                                                state.want_ignite_explosion = Some(i);
                                            }
                                        },
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut e.ignition_frame)
                                            .range(0..=1_000_000)
                                            .speed(1.0),
                                    );
                                });
                                slider_f32(ui, "Radius", &mut e.radius, (0.08, 3.0), " m");
                                slider_f32(ui, "Impulse", &mut e.impulse, (0.0, 25.0), " m/s");
                                slider_f32(
                                    ui,
                                    "Shock speed",
                                    &mut e.shock_speed,
                                    (0.0, 20.0),
                                    " m/s",
                                );
                                slider_f32(
                                    ui,
                                    "Shock decay",
                                    &mut e.shock_decay,
                                    (0.05, 3.0),
                                    " s",
                                );
                                slider_f32(
                                    ui,
                                    "Impulse duration",
                                    &mut e.impulse_duration,
                                    (0.03, 0.8),
                                    " s",
                                );
                                slider_f32(
                                    ui,
                                    "Ring strength",
                                    &mut e.ring_strength,
                                    (0.0, 14.0),
                                    " m/s",
                                );
                                slider_f32(ui, "Fuel dose", &mut e.fuel, (0.0, 10.0), "");
                                slider_f32(ui, "Smoke dose", &mut e.smoke, (0.0, 10.0), "");
                                slider_f32(ui, "Temp dose", &mut e.temp, (0.0, 2.0), "");
                                slider_f32(
                                    ui,
                                    "Core duration",
                                    &mut e.core_duration,
                                    (0.02, 1.2),
                                    " s",
                                );
                                slider_f32(ui, "Ring smoke", &mut e.ring_smoke, (0.0, 6.0), "");
                                slider_f32(ui, "Afterburn", &mut e.afterburn, (0.0, 3.0), "");
                                slider_f32(
                                    ui,
                                    "Afterburn delay",
                                    &mut e.afterburn_delay,
                                    (0.0, 2.5),
                                    " s",
                                );
                            });
                        }
                        if ui.button("Add explosion").clicked()
                            && state.params.explosions.len() < MAX_EXPLOSIONS
                        {
                            state.params.explosions.push(crate::params::Explosion {
                                position: [domain * 0.5, 1.0, domain * 0.5],
                                ..crate::params::Explosion::default()
                            });
                        }
                    });
                    if let Some(i) = remove_explosion_idx
                        && i < state.params.explosions.len()
                    {
                        state.params.explosions.remove(i);
                    }

                    // Point lights (issue #15 phase 2; empty = sun-only)
                    let mut remove_light_idx: Option<usize> = None;
                    egui::CollapsingHeader::new(
                        RichText::new(format!(
                            "Point lights ({})",
                            state.params.point_lights.len()
                        ))
                        .strong()
                        .color(TEXT_MAIN),
                    )
                    .default_open(true)
                    .show(ui, |ui| {
                        for (i, l) in state.params.point_lights.iter_mut().enumerate() {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut l.enabled,
                                        RichText::new(format!("Light {}", i + 1))
                                            .strong()
                                            .color(TEXT_MAIN)
                                            .size(12.5),
                                    );
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if ui.small_button("Remove").clicked() {
                                                remove_light_idx = Some(i);
                                            }
                                        },
                                    );
                                });
                                color_row(ui, "Colour", &mut l.color);
                                slider_f32(ui, "Position X", &mut l.position[0], (-4.0, domain + 4.0), "");
                                slider_f32(ui, "Position Y", &mut l.position[1], (-4.0, domain + 4.0), "");
                                slider_f32(ui, "Position Z", &mut l.position[2], (-4.0, domain + 4.0), "");
                                slider_f32(ui, "Intensity", &mut l.intensity, (0.0, 8.0), "");
                                slider_f32(ui, "Range", &mut l.range, (0.25, 16.0), "");
                            });
                        }
                        ui.label(
                            RichText::new("No shadow march for point lights (v1) — light leaks through dense smoke.")
                                .color(TEXT_MUTED)
                                .size(11.0),
                        );
                        if ui.button("Add light").clicked()
                            && state.params.point_lights.len() < MAX_POINT_LIGHTS
                        {
                            state.params.point_lights.push(
                                crate::params::PointLight::new(
                                    [domain * 0.75, domain * 0.375, 2.0],
                                    [1.0, 0.75, 0.45],
                                    2.0,
                                    8.0,
                                ),
                            );
                        }
                    });
                    if let Some(i) = remove_light_idx
                        && i < state.params.point_lights.len()
                    {
                        state.params.point_lights.remove(i);
                    }

                });
        });

    // Apply every queued K-button key now that object borrows ended.
    let pending = take_anim_keys(ui);
    if !pending.is_empty() {
        for (field, value) in pending {
            state.params.add_key(&field, cur_frame_for_keys, value);
        }
        state.params.clamp();
    }

    // ---------- central viewport ----------
    egui::CentralPanel::default()
        // Transparent: the GPU volume render is blitted into this area
        // underneath egui; an opaque fill here would cover it.
        .frame(egui::Frame::new().fill(Color32::TRANSPARENT))
        .show(ui, |ui| {
            // egui can let the central rect extend under the inspector
            // when panel content overflows wide; clamp the viewport to
            // the inspector's allocated outer left edge so the volume
            // blit, gizmo and outlines stop exactly at the panel border.
            let mut rect = ui.max_rect();
            if state.inspector_panel_left.is_finite()
                && state.inspector_panel_left > rect.min.x + 1.0
            {
                rect.max.x = rect.max.x.min(state.inspector_panel_left);
            }
            state.viewport_rect = rect;
            // Camera buttons (top left) + Blender-style view gizmo (top right).
            if ui
                .put(
                    egui::Rect::from_min_size(
                        egui::pos2(rect.min.x + 10.0, rect.min.y + 10.0),
                        Vec2::new(118.0, 28.0),
                    ),
                    egui::Button::new("Reset camera"),
                )
                .clicked()
            {
                actions.frame_camera = true;
            }
            if ui
                .put(
                    egui::Rect::from_min_size(
                        egui::pos2(rect.min.x + 136.0, rect.min.y + 10.0),
                        Vec2::new(118.0, 28.0),
                    ),
                    egui::Button::new("Frame domain"),
                )
                .clicked()
            {
                actions.frame_camera = true;
            }
            view_gizmo(ui, rect, state, camera);
            // Object/domain outlines (issue #31): egui paints over
            // the volume, so they stay visible through the smoke.
            if state.params.show_object_outlines {
                let eval = state
                    .params
                    .evaluated_at(perf.sim_frame.min(u32::MAX as u64) as f32);
                object_outlines_overlay(
                    ui,
                    rect,
                    state,
                    camera,
                    perf.sim_frame.min(u32::MAX as u64) as u32,
                    &eval,
                );
            }
        });

    if state.pending_reset {
        state.pending_reset = false;
        actions.reset_sim = true;
    }
    // Mirror one-shot actions onto AppState flags: the window loop consumes
    // them after the egui run (the closure return value is discarded).
    state.want_reset |= actions.reset_sim;
    state.want_step |= actions.step_once;
    state.want_screenshot |= actions.screenshot;
    state.want_export |= actions.export_sequence;
    state.want_export_flipbook |= actions.export_flipbook;
    state.want_export_vdb |= actions.export_vdb;
    state.want_frame_camera |= actions.frame_camera;
    if actions.save_preset.is_some() {
        state.want_save = actions.save_preset.clone();
    }
    actions
}

use egui::Align2;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{Params, Preset};

    fn preset(name: &str, params: Params) -> Preset {
        Preset {
            name: name.to_string(),
            description: String::new(),
            tags: Vec::new(),
            category: String::new(),
            params,
        }
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)] // test pokes fields on a default
    fn apply_preset_preserves_view_prefs() {
        // User's current prefs: all distinctive non-defaults.
        let mut cur = Params::default();
        cur.transparent_background = true;
        cur.show_floor = false;
        cur.show_bounds = true;
        cur.auto_quality = false;
        cur.resolution_scale = 1.75;
        cur.camera_fov_deg = 35.0;
        cur.background = [0.3, 0.2, 0.1];
        cur.exposure = 2.5;
        cur.fps = 24.0;
        cur.loop_frames = 90;
        cur.loop_mode = LoopMode::Seamless;
        cur.loop_blend_frames = 5;
        cur.show_object_outlines = false;
        cur.domain_size = 12.0;
        // Preset: opposite prefs + different scene content.
        let mut pp = Params::default();
        pp.domain_size = 6.0;
        pp.buoyancy = 9.0;
        pp.seed = 42;
        pp.fire_palette = 2;
        let mut state = AppState::new(
            cur,
            vec![preset("Other", pp), preset("Second", Params::default())],
            "Other".to_string(),
        );
        state.apply_preset(0);
        // Scene content taken from preset.
        assert!((state.params.buoyancy - 9.0).abs() < 1e-6);
        assert_eq!(state.params.seed, 42);
        assert_eq!(state.params.fire_palette, 2);
        assert_eq!(state.seed_input, "42");
        assert!(state.pending_reset);
        assert_eq!(state.active_preset, "Other");
        // Prefs preserved.
        assert!(state.params.transparent_background);
        assert!(!state.params.show_floor);
        assert!(state.params.show_bounds);
        assert!(!state.params.auto_quality);
        assert!((state.params.resolution_scale - 1.75).abs() < 1e-6);
        assert!((state.params.camera_fov_deg - 35.0).abs() < 1e-6);
        assert_eq!(state.params.background, [0.3, 0.2, 0.1]);
        assert!((state.params.exposure - 2.5).abs() < 1e-6);
        assert!((state.params.fps - 24.0).abs() < 1e-6);
        assert_eq!(state.params.loop_frames, 90);
        assert_eq!(state.params.loop_mode, LoopMode::Seamless);
        assert_eq!(state.params.loop_blend_frames, 5);
        assert!(
            !state.params.show_object_outlines,
            "outlines pref preserved"
        );
        // Domain is a scene field (issue #32): the preset's wins.
        assert!((state.params.domain_size - 6.0).abs() < 1e-6);

        // Switch away and back: prefs still the user's originals.
        state.apply_preset(1);
        state.apply_preset(0);
        assert!(state.params.transparent_background);
        assert!((state.params.fps - 24.0).abs() < 1e-6);
        assert_eq!(state.params.loop_frames, 90);
    }

    #[test]
    fn export_format_parse_and_extension() {
        use super::ExportFormat::*;
        assert_eq!(ExportFormat::parse("png"), Some(Png));
        assert_eq!(ExportFormat::parse("JPG"), Some(Jpeg));
        assert_eq!(ExportFormat::parse("jpeg"), Some(Jpeg));
        assert_eq!(ExportFormat::parse("WebP"), Some(WebP));
        assert_eq!(ExportFormat::parse("gif"), Some(Gif));
        assert_eq!(ExportFormat::parse("tga"), Some(Tga));
        assert_eq!(ExportFormat::parse("tiff"), None);
        assert_eq!(ExportFormat::parse(""), None);
        assert_eq!(ExportFormat::parse("bmp"), None);
        let mut exts: Vec<&str> = ExportFormat::ALL.iter().map(|f| f.extension()).collect();
        let n = exts.len();
        exts.sort();
        exts.dedup();
        assert_eq!(exts.len(), n, "extensions unique");
        assert!(
            ExportFormat::ALL
                .iter()
                .all(|f| !f.extension().starts_with('.'))
        );
    }

    fn snapped_default_rig() -> crate::camera::CameraRig {
        let mut rig = crate::camera::CameraRig::new();
        rig.snap();
        rig
    }

    fn default_view(rig: &crate::camera::CameraRig, rect: egui::Rect) -> super::ViewProj {
        let (fwd, right, up) = rig.basis();
        super::ViewProj {
            eye: rig.eye(),
            fwd,
            right,
            up,
            tan_half: (50.0f32 * 0.5).to_radians().tan(),
            aspect: rect.width() / rect.height(),
            ortho: rig.ortho,
            dist: rig.current.dist,
        }
    }

    #[test]
    fn outline_projection_centres_the_camera_target() {
        let rig = snapped_default_rig();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let view = default_view(&rig, rect);
        // The camera target lies on the view axis: must land dead centre.
        let p = view.project(rig.current.target, rect).expect("in front");
        assert!((p.x - 400.0).abs() < 0.5, "x={}", p.x);
        assert!((p.y - 300.0).abs() < 0.5, "y={}", p.y);
        // Behind the eye: no projection (perspective).
        let behind = vsub(rig.eye(), vscale(rig.basis().0, 2.0));
        assert!(view.project(behind, rect).is_none());
        // A point above the target (+up in view space) lands higher.
        let above = vadd(rig.current.target, vscale(rig.basis().2, 1.0));
        let pa = view.project(above, rect).expect("in front");
        assert!(
            pa.y < 300.0,
            "above-target point must be up-screen: {}",
            pa.y
        );
    }

    #[test]
    fn outline_projection_ortho_matches_frustum_at_target() {
        let mut rig = snapped_default_rig();
        rig.ortho = true;
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let view = default_view(&rig, rect);
        let p = view
            .project(rig.current.target, rect)
            .expect("ortho centre");
        assert!((p.x - 400.0).abs() < 0.5 && (p.y - 300.0).abs() < 0.5);
        // One half-height above the target along view-up = top edge.
        let half_h = rig.current.dist * (25.0f32).to_radians().tan();
        let top_point = vadd(rig.current.target, vscale(rig.basis().2, half_h));
        let pt = view.project(top_point, rect).expect("ortho top");
        assert!(pt.y.abs() < 0.5, "y={}", pt.y);
    }

    #[test]
    fn outline_builders_cover_each_object_kind() {
        use crate::params::{Collider, ColliderKind, ForceKind, ForceObject, PointLight};
        let mut p = Params::default();
        p.emitters.clear();
        p.domain_size = 12.0;
        // Empty scene: just the 12 domain-box edges, no labels.
        let (segs, labels) = super::build_object_outlines(&p, 0);
        assert_eq!(segs.len(), 12);
        assert!(labels.is_empty());

        // One of each enabled object kind.
        p.emitters.push(crate::params::Emitter::new(
            [6.0, 0.2, 6.0],
            1.0,
            2.0,
            1.0,
            1.0,
            0.5,
            0.5,
        ));
        let mut vortex = ForceObject::new(ForceKind::Vortex, [6.0, 5.0, 6.0], 1.2, 2.0);
        vortex.axis = [0.0, 1.0, 0.0];
        vortex.axial_half_len = 2.0;
        let mut duct = ForceObject::new(ForceKind::Line, [6.0, 3.0, 6.0], 0.8, -4.0);
        duct.axis = [1.0, 0.0, 0.0];
        duct.axial_half_len = 1.5;
        p.forces = vec![vortex, duct];
        let plane = Collider {
            kind: ColliderKind::Plane,
            position: [6.0, 9.0, 6.0],
            normal: [0.0, -1.0, 0.0], // ceiling: solid above
            ..Default::default()
        };
        p.colliders = vec![plane];
        p.point_lights = vec![PointLight::new([9.0, 6.0, 3.0], [1.0, 0.8, 0.5], 2.0, 5.0)];
        let (segs, labels) = super::build_object_outlines(&p, 0);
        let texts: Vec<&str> = labels.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["E1", "F1", "F2", "C1", "L1"]);
        assert!(segs.len() > 40, "geometry for every kind: {}", segs.len());
        assert!(
            segs.iter().all(|s| vfinite(s.a) && vfinite(s.b)),
            "no non-finite segments"
        );

        // Disabled objects produce nothing (domain only again).
        for e in &mut p.emitters {
            e.enabled = false;
        }
        for f in &mut p.forces {
            f.enabled = false;
        }
        for c in &mut p.colliders {
            c.enabled = false;
        }
        for l in &mut p.point_lights {
            l.enabled = false;
        }
        let (segs, labels) = super::build_object_outlines(&p, 0);
        assert_eq!(segs.len(), 12);
        assert!(labels.is_empty());
    }

    #[test]
    fn apply_preset_out_of_range_is_noop() {
        let mut state = AppState::new(
            Params::default(),
            vec![preset("Only", Params::default())],
            "Only".to_string(),
        );
        let before = state.params.buoyancy;
        state.apply_preset(99);
        assert_eq!(state.params.buoyancy, before);
        assert!(!state.pending_reset);
    }
}
