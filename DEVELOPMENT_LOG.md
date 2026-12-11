# Development Log

Append-only, dated entries for humans and AI agents continuing this project.
Newest first. Each entry: what changed, why, and how it was verified.

---

## 2026-12-11 — v0.1.0 baseline: GPU sim + raymarcher + UI + headless CLI

**Shipped baseline (see ROADMAP.md for phase status).**

### What was built

- Rust crate `spectrum` (edition 2024): `wgpu 30` (Vulkan/Metal/DX12),
  `winit 0.30`, `egui 0.38` (+ `egui-wgpu`, `egui-winit`), `pollster`,
  `serde(_json)`, `image` (PNG only). That is the entire dependency list.
- GPU stable-fluids sim on ping-ponged `rgba16float` 3D textures
  (velocity; scalars = smoke/fuel/temperature): forces (buoyancy, wind,
  curl-noise turbulence from a tileable CPU-generated noise texture,
  clamped vorticity confinement, drag, soft walls) → divergence →
  Jacobi pressure (warm-started) → gradient subtract → semi-Lagrangian
  advection (+ combustion coupling: fuel burns → heat + smoke) → emitter
  injection (up to 4, swirl + up-draught). Grid 48³–128³, substeps.
- Raymarched renderer: jittered front-to-back marching, noise-eroded
  smoke, fuel×heat flame shaped by a 4-stop ramp × 4 palettes, smoke lit
  by ambient + Henyey-Greenstein sun + flame glow, studio floor with
  fwidth-AA grid + soft contact shadow, bounds helper, ACES tonemap.
- egui UI: top transport bar, preset library (8 built-ins + user JSON in
  `presets/`), inspector (Simulation/Fire/Smoke/Render/Emitters),
  status bar with FPS graph, viewport orbit/pan/zoom, keyboard
  shortcuts, snapshot + PNG-sequence export, preset save.
- Headless CLI (`--headless --preset … --frames … --snapshot …`) renders
  off-screen PNGs; also prints field statistics (smoke/fuel/temp maxima,
  |v|, smoke centroid/top height) — invaluable for debugging the sim.
- CI (`ci.yml`) and release (`release.yml`) GitHub Actions for
  Windows/Ubuntu/macOS; `docs/PACKAGING.md`; 5 unit tests (presets,
  JSON round-trip, clamping).

### Verified

- `cargo test` (5 passed), `cargo clippy --all-targets -- -D warnings`
  (clean), `cargo fmt --check` (clean).
- Headless renders of all 8 presets inspected visually; windowed app
  screenshot-reviewed at 144 fps (RTX 4080 SUPER, Vulkan).

### Bugs found & fixed during bring-up (read before touching these areas)

1. **Divergence texture bound as sampled + storage in one bind group** →
   wgpu validation error. Fix: 16 sim bind groups indexed
   `(vel,scal,press,div_mode)`; the unused div slot binds a 1×1×1 dummy
   texture. Do not "simplify" back to 8 groups.
2. **Vorticity confinement explosion** (|v| reached 113,456): the
   world-space confinement term needs the `h²` conversion factor and,
   even then, grows quadratically with velocity at cell-scale shear.
   Fix: `h²` factor + magnitude clamp (4.0), turbulence force clamp
   (8.0), hard velocity clamp (±25) in forces/sources. Without clamps
   the velocity wipes scalars via far backtraces (fields look "empty").
3. **Noise texture octave amps**: first version had the highest-frequency
   octave strongest → turbulence/render gradients were enormous.
   Amps are now `[0.10, 0.22, 0.45, 0.85]` for periods `[4,8,16,32]`.
4. **Weak/narrow emitters pool on the floor**: emitters with radius
   ≲0.5 world and low temperature don't form plumes (projection +
   turbulence shred them). Working presets use radius ≥0.7 and a warm
   core; Chimney Smoke is intentionally warm (temp 0.9, fuel 0) — temp
   is invisible without fuel, so grey smoke still reads as "cold".
5. **egui 0.38 API surprises**: `Panel::left/top/right/bottom` +
   `CentralPanel::show(ui, …)` (no `SidePanel`/`TopBottomPanel`/ctx
   panel forms), `Context::run_ui`, `tessellate(shapes, ppp)`,
   `FullOutput.textures_delta`, `style_of/set_style_of(Theme::Dark)`,
   `egui_wants_keyboard_input()`, `color_edit_button_srgb(&mut [u8;3])`.
6. **Fonts are tofu without the feature**: egui 0.38's `default = []`;
   bundled fonts require `features = ["default_fonts", …]`.
7. **CentralPanel opaque fill covers the volume**: the panel frame must
   be transparent; the volume is blitted underneath egui into the
   central rect (last frame's rect, physical pixels).
8. **Font-atlas loss on surface-outdated frames**: upload egui texture
   deltas *before* `get_current_texture()`; an early return otherwise
   drops the one-time font delta forever.
9. **Slider thumbs stuck at 0 in RTL layout**: wrap sliders in plain
   horizontal layout (label + slider), never `right_to_left` +
   `add_sized`. Verified visually.
10. **Raymarch Y inversion**: framebuffer y is down — flip NDC y in the
    render shader (`1.0 - (fragPos.y/res.y)*2.0`).

### Parameter tuning anchors (don't regress)

- Healthy Campfire @64³: smoke max ≈3–4, fuel ≈2.6, temp 2.0 (clamped),
  |v| ≈6.5, smoke centroidY ≈2.5, topY ≈6.7 after 5 s warmup.
- Flame colour: `(temp*0.55 + bias) * clamp(fuel*1.3)` — white-hot base
  needs temp saturation; if temp equilibrium drops, base goes dull red.
- `field_stats` + headless prints are the fastest way to sanity-check
  sim changes before eyeballing renders.

### Known limitations / next steps

- Smoke shading has no self-shadowing (light marching) yet; white-ish
  smoke on bright presets is the main visual gap (see ROADMAP M4/M5).
- No flipbook/VDB export yet (PNG sequences only). See ROADMAP.
- `Instance::default()` backend selection; consider explicit
  `InstanceDescriptor` if DX12 shader-compiler warnings appear.
- macOS/Linux builds are CI-verified only so far (no local hardware).

---

## 2026-12-11 — Project kickoff

- Empty git repo (`origin git@github.com:lrntz/spectrum-gen`), Rust
  1.100, RTX 4080 SUPER + Vulkan 1.4 available for verification.
- Sub-agents produced `ROADMAP.md`, `docs/UI_SPEC.md`, CI/release
  workflows and `docs/PACKAGING.md` in parallel with the core build.
- Decisions recorded in ROADMAP.md decision log (wgpu over raw
  Vulkan/DX12/Metal; egui; grid fluids over sprites; minimal deps;
  JSON `Params` as preset format).
