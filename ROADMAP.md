# Spectrum — Roadmap & Project Log

> Real-time GPU volumetric fire/smoke engine in Rust. Live simulation,
> live raymarched preview, game/VFX-ready export — rivaling JangaFX EmberGen.
>
> **Status rule:** this file is the *plan*. It must never claim shipped work.
> Current status, proof, and perf numbers live only in `DEVELOPMENT_LOG.md`.
> All items below are `[planned]` until ticked by a verified log entry.

- **Status:** [in-progress] - v0.11.2 shipped 2026-12-14 (M0-M2 done,
  M3-M5 partial with timeline authoring, M6 in progress); proof in
  `DEVELOPMENT_LOG.md`
- **Started:** 2026-12-11
- **Stack (target):** Rust · wgpu (Vulkan/Metal/DX12) · winit + egui · WGSL compute
- **Audience:** future agents/models and human contributors. Read this first,
  then `DEVELOPMENT_LOG.md`, then code.

---

## 1. Vision & Positioning

### Vision

Spectrum is a focused, cross-platform, real-time pyro tool: an artist changes
a slider and the fire/smoke simulation *and* its rendered preview change
immediately on the GPU — no offline bake, no waiting to preview an export.
Effects are tuned interactively, looped/played back, then exported as
game-ready flipbooks / PNG sequences (later: VDB and richer passes) for use
in game engines (Unity/Unreal/Godot) and DCCs (Blender/Maya/Houdini).

Success = the *short* EmberGen loop — tweak → see it → export it in seconds —
reproduced with an open, inspectable, minimal-dependency Rust codebase.

### What EmberGen actually is (parity baseline, researched 2026-12-11)

JangaFX EmberGen (1.x shipping; 2.0 publicly roadmapped for 2025/26) is a
proprietary, GPU-based, real-time volumetric fluid simulator for fire, smoke,
explosions and magic/energy effects, aimed mainly at game VFX (100+ presets,
used in 200+ studios). Its real feature set:

| Area | EmberGen 1.x (shipping) | EmberGen 2.0 (announced roadmap) |
|---|---|---|
| Simulation | Real-time GPU fluid sim; forward-only (no scrub back in 1.x) | Sparse sim (huge virtual 8192³, ~10–15× voxels), new combustion model, volume caching + scrubbing, retiming / scene FPS, variable component injection (multi-fuel/color voxels), spline shapes & forces |
| Authoring UI | Node graph: Simulation, Emitter+Shape, Force, Collider, Volume (post), Shading, Light, Camera, Render, Export-VDB; Properties panel, parameter palette, keyframing, randomization → variations | New GPU particle system (500M+ particles claim), spline tooling |
| Presets | 100+ `.ember` preset projects (read-only, binary-ish project files), tags/categories | — |
| Looping/playback | Looping sims + timeline (play/pause/reset/step, loop bounds), flipbook/sequence inspector with channel & pass preview | Sim caching enables true scrub |
| Import | Animated FBX/Alembic meshes as emitters/colliders, FBX cameras, backplates | Import animated VDB to resume/cache; USD support |
| Export (render) | Image sequences & flipbooks/sprite-sheets (EXR/PNG/TGA); passes: final RGBA, motion vectors, 6-point lighting, normals, depth, masks/emissive; arbitrary channel packing (R/G/B/A knobs) | Path-traced renderer |
| Export (data) | OpenVDB (density/flames channels etc., per-DCC axis/unit choices), Alembic particles | — |
| Platforms | Windows + Linux only (macOS unsupported in 1.x); GTX 1060-class min GPU; closed source, ~US$300 perpetual + maintenance | macOS edition planned |

Sources: jangafx.com/software/embergen, docs.jangafx.com (Getting Started,
VDB Export, UI Reference), CG Channel on EmberGen 2.0 (2025-01-27).

### What "parity" means for Spectrum (tiered, honest)

- **MVP parity (must-have):** real-time GPU fire/smoke sim; immediate
  raymarched preview that updates live; play/pause/reset/loop timeline;
  a useful preset library; one-click PNG-sequence *and* flipbook export.
  This is the EmberGen core loop, minus its node graph.
- **Production parity (target):** better passes (depth/normals/motion),
  OpenVDB export, mesh/camera import for emitters/colliders, multi-emitter
  scenes with a node/graph authoring model, randomization/variations,
  keyframed parameters, flipbook inspector/preview.
- **Stretch parity (only if MVP lands well):** sparse simulation, volume
  caching/scrubbable playback, sim retiming, GPU particles + Alembic
  particle export, USD. Explicitly *not* v1 goals.
- **Non-goals:** general DCC/compositing, offline path-traced hero rendering,
  liquids/cloth/destruction, audio (irrelevant to a pyro/Rust core), a
  marketplace backend. Preset sharing = plain JSON files, not a service.

### Differentiation (where Spectrum should win, not just copy)

1. **Open & minimal:** inspectable WGSL/Rust, tiny dependency list, single
   binary. Presets are human-diffable JSON, not a proprietary binary format.
2. **Cross-platform from day one:** wgpu → Windows/Linux/macOS, including
   Apple Silicon, via one codebase (EmberGen 1.x has no macOS build).
3. **Live everywhere:** preview is the actual sim state raymarched on GPU;
   parameter changes apply next step, not after a re-render.
4. **Scriptable/headless:** the same sim+renderer runs window-less from CLI
   (CI/render-farm friendly) — PNG sequences reproducible from a preset JSON.
5. **Deterministic by design:** seeded noise, `Params` serialized to JSON,
   so an export can be regenerated bit-for-bit-ish from its preset.

Known gaps vs EmberGen today (accepted, tracked in §3/Future): no node
graph, no particles, no mesh/VDB import-export, no render passes beyond
RGBA, no sparse sim, no keyframing/randomization. Parity claims must name
the tier above; never claim unqualified "EmberGen parity".

---

## 2. Architecture Summary [implemented v0.1.0]

One sentence: a stable-fluids solver + a raymarcher, both as wgpu compute/
render passes over 3D textures, driven by one central `Params` struct,
shown in an egui viewport, and runnable head-less.

```
wgpu device/queue
  ├─ Sim (compute, fixed-dt steps)          ping-pong 3D textures
  │    velocity (RGB vec3 field) · smoke/density · fuel · temperature
  │    (RGBA16F velocity + packed scalars, or separate R16F planes — TBD M1)
  ├─ Renderer (fullscreen raymarch)         reads sim textures → viewport /
  │    ray–box entry-exit, density march, blackbody fire + smoke scatter   offscreen target
  ├─ egui UI (winit window)                 panels over the 3D viewport
  └─ Export (readback)                      render target → image crate encode
```

### Simulation (stable fluids on a regular grid) [planned]

Per step, in order (each is a compute dispatch; sizes from `Params`):

1. **Emit** — splat fuel/smoke/temperature/velocity from emitter shape(s)
   (sphere/box/disc/cylinder falloff) into the grid.
2. **Curl/turbulence** — vorticity confinement + curl-noise force so plumes
   curl instead of looking laminar.
3. **External forces + buoyancy** — gravity on smoke, hot rises (temperature
   → +Y), wind/drag terms.
4. **Advect velocity** — semi-Lagrangian: backtrace `p − dt·v(p)`, trilinear
   sample; optional MacCormack if cost allows.
5. **Project** — divergence → pressure Poisson solve by Jacobi iteration
   (typed iteration count in `Params`, default budget tuned at 128³) →
   subtract pressure gradient so the field is ~divergence-free.
6. **Advect scalars** — same semi-Lagrangian step for smoke/fuel/temperature;
   mild dissipation/clamp (fuel consumption + heat release in the reaction
   step couples temperature↔fuel so flames self-sustain and die out).
7. **Boundary** — open top/sides (domain-relative), no-through-flow walls
   where a collider/shape demands it (v1: domain box only).

Grid is dense (not sparse) in v1: 64³ dev default, 128³ quality target.
Ping-pong storage doubles VRAM — budget in §5 risks. All passes are
resolution-parameterized; no pass may hard-code grid size.

### Renderer (raymarched volume) [planned]

- Fullscreen pass: per-pixel ray from camera through domain AABB.
- March N steps (adaptive by `Params.quality`): sample density (smoke) and
  flame intensity (`temperature × fuel`), accumulate transmittance
  (Beer–Lambert absorption), shade smoke with a simple scattering term
  (phase approximation + ambient/sky) and fire with a **blackbody palette**
  (temperature → black→red→orange→yellow→white ramp).
- Jittered step start to hide banding; early ray termination at high alpha.
- Background: dark/checker or scene-clear color; domain box debug view
  toggle (wireframe-ish) to judge emitter fit.
- Camera: orbit/pan/zoom viewport camera (v1), fixed export camera = same
  camera unless/until camera import lands (Future).

### UI & CLI [planned]

- **Window:** winit event loop; egui (`egui-wgpu`) side panels + central
  viewport texture rendered by the raymarcher. Panels: Simulation, Emitter,
  Rendering, Export, Presets. Play/pause/step/reset/loop controls.
- **Headless CLI:** `spectrum --headless --preset presets/torch.json
  --frames 120 --out out/frame_` runs sim+renderer offscreen, writes PNGs
  (and later flipbook), no window. GUI and CLI share one code path.

### Module layout (as built)

```
src/main.rs            entry: GUI vs headless dispatch (clap-free arg parse, see D-004)
src/params.rs          Params { sim, emitter(s), render, export } — serde JSON presets
src/app.rs             winit+egui app state, viewport camera, playback/loop state
src/ui.rs              egui panels (sliders bound directly to Params fields)
src/sim.rs             sim textures, pipeline setup, step dispatch order above
src/render.rs          raymarch pipeline, camera uniforms, quality scaling
src/export.rs          offscreen render → PNG sequence / flipbook packing, readback
src/presets.rs         load/save/list presets/*.json, defaults
src/shaders/*.wgsl     one file per pass: emit, curl, advect, divergence,
                       pressure, project, react, raymarch
presets/*.json         shipped example effects (torch, campfire, explosion…)
```

---

## 3. Phased Roadmap

Checkbox rule: tick only with a `DEVELOPMENT_LOG.md` entry citing how it was
verified (command/output/perf). `[ ]` = planned, `[~]` = in progress.

### M0 - Foundation + window + UI shell [done]

- [ ] Cargo scaffold: wgpu + winit + egui pinned, `cargo build/run/test` green
- [ ] Window opens; egui shell draws panels; viewport placeholder clears
      to a test color; resize/DPI handled on Win/Linux/macOS
- [ ] `Params` struct (serde) with defaults; sliders edit values live in a
      debug readout; preset JSON save/load round-trips
- [ ] WGSL smoke test: one compute "hello kernel" dispatched and read back
- Exit: `cargo run` shows empty UI shell; `cargo test` passes; logged.

### M1 - Sim core (stable fluids) [done]

- [ ] Ping-pong 3D textures (velocity, smoke, fuel, temperature); readback
      debug view of one scalar slice to verify fields visually
- [ ] Emitter splat (sphere) + semi-Lagrangian advection (velocity + scalars)
- [ ] Buoyancy + curl-noise/vorticity forces; reaction (fuel→heat, cooling)
- [ ] Divergence + Jacobi pressure solve + gradient subtract (iteration
      count is a `Params` field)
- [ ] Fixed-dt stepping decoupled from render FPS; step budget logged
- Exit: 64³ plume rises/curls live; 128³ step time measured & logged.

### M2 - Renderer (raymarched preview) [done]

- [ ] Ray–AABB march; density accumulation; blackbody fire ramp; smoke shade
- [ ] Orbit camera; quality = march steps × sim res (64³/128³ profiles)
- [ ] Domain-box + solid-debug view toggles; jitter/early-exit anti-banding
- Exit: fire looks like fire (not a gray box) with live param tweaks.

### M3 - Presets, emitters, playback [partial: 8 presets, emitter shapes, forces + colliders, scene FPS + repeat loop (v0.5.0–v0.6.0); seamless loop + keyframes + emitter paths (v0.11.0); loop-start offset/scrubbing pending]

- [ ] ≥3 shipped presets (torch/campfire, smoke plume, explosion puff)
      as JSON; preset picker in UI; "save my preset" writes JSON
- [ ] Emitter shapes: sphere/box/disc/cylinder; position/size/rate sliders;
      2nd emitter (list in `Params`, UI add/remove) [planned]
- [ ] Play/pause/step/reset; looping mode (restart at frame N, optional
      seamless blend later); frame counter + FPS/sim-ms readout
- Exit: a preset reproduces its look from JSON alone after restart.

### M4 - Export: PNG sequence + flipbook + headless CLI [done: PNG sequence + flipbook + headless + GUI flipbook/inspector-lite (v0.7.0); TGA in v0.6.0; JPEG/WebP/GIF in v0.8.0; EXR linear HDR + render passes/channel packing in v0.10.0]

- [ ] Offscreen render at chosen res/frames; PNG sequence writer (via
      `image` crate), deterministic frame naming, alpha preserved
- [ ] Flipbook packer: frames tiled into one texture + cols/rows metadata
      (JSON sidecar or filename convention); flipbook preview/playback
      widget in UI (inspector-lite)
- [ ] Headless CLI mode (same sim/render path, no window); `--preset`,
      `--frames`, `--out`, `--width/height`, `--seed` args
- Exit: headless run produces a watchable sequence + valid flipbook;
      a third party could import the flipbook in a game engine.

### M5 - Polish: camera, quality scaling, perf [partial: adaptive steps, Blender camera (MMB/numpad/ortho/zoom-to-cursor), screenshot done; GPU timestamps + tooltips pending]

- [ ] Adaptive quality: auto march steps / pressure iterations / sim res
      vs frame budget (with manual override); resolution scaling
- [ ] Camera: smooth orbit, FOV, export-camera lock, screenshot button
- [ ] Perf readout: sim ms, render ms, GPU timestamp queries (wgpu
      `timestamp_query` feature where available, graceful fallback)
- [ ] Friction pass: every slider labeled with units/tooltip; error states
      (no GPU, too-large grid) shown in UI, not panics
- Exit: 128³ interactive on a mid-range GPU with numbers in the log.

### M6 - Packaging, CI, releases [in-progress: workflows written; first release in progress]

- [ ] CI (GitHub Actions): build+test on Windows/Linux/macOS; clippy/fmt
      gates; shader compile check in CI
- [ ] Release binaries: Win (DX12/Vulkan), Linux (Vulkan),
      macOS (Metal, Apple Silicon + Intel if fine); smoke-run headless
      export on each runner (or documented manual check)
- [ ] GPU matrix sanity: NVIDIA + AMD + Apple Silicon feedback recorded
      in log (driver quirks, fallbacks); versioned tags `v0.x`
- Exit: a stranger can download, run, export a flipbook — per-OS notes.

### Future (post-M6, unordered; pick by demonstrated demand) [planned]

- [ ] OpenVDB export (density + flames grids; Blender/Maya/Houdini-ready)
- [ ] Richer render passes: depth, normals, motion vectors, channel-packed
      flipbooks (game-engine "6-point light"-style packs)
- [ ] Alembic flipbook/particles + sprite-sheet variants for engines
- [ ] GPU particles (sparks/embers/debris) emitted from/tracked by the sim
- [ ] Mesh import (glTF first — no FBX SDK dependency) as emitter/collider;
      path emitters shipped v0.11.0 (#8); richer domain shapes (cylinder,
      custom SDF) open
- [~] Multi-emitter graph / node editor (only atop a proven single-sim
      `Params` model; nodes compile *to* `Params`, not replace it) —
      phase-0 spike landed 2026-12-15 (`docs/NODE_GRAPH_EVAL.md`,
      decision D-007); MVP canvas UI is the next step, opt-in only
- [ ] Sim caching for scrubbing, retiming curves; keyframed parameters
      shipped v0.11.0 (#12); randomization/variation batch export shipped
      v0.10.0 (#13)
- [~] Sparse/NanoVDB-style sim or renderer (the EmberGen-2.0 leap) — big;
      decision D-006 (2026-12-15, `docs/SPARSE_EVAL.md`): stay dense,
      revisit on demonstrated >128³ interactive need or a proven
      512³-virtual prototype; prototype itself still planned
- [ ] Community preset marketplace = preset JSON index/repo conventions,
      thumbnails (PNG flipbook previews), tags — no hosted backend
- [ ] GPU timestamp profiling UI, VRAM/resolution scaling profiles,
      multi-GPU: explicitly out of scope unless profiling demands it

---

## 4. Decision Log

| Date | ID | Decision | Rationale | Alternatives rejected |
|---|---|---|---|---|
| 2026-12-11 | D-001 | **wgpu** as the only graphics/compute API (Vulkan/Metal/DX12 backends) | One Rust API + WGSL reaches Win/Linux/macOS incl. Apple Silicon; compute + 3D textures mature; no per-API shader forks | Raw `ash`/DX12/Metal: 3× code, 3× shader dialects, no benefit at this scope. OpenGL: deprecated compute story, Apple dropped it |
| 2026-12-11 | D-002 | **egui** (+ `egui-wgpu`) for UI over a wgpu viewport | Immediate-mode bindings map 1:1 onto live `Params` sliders; tiny dep footprint; no widget-toolkit licensing/skinning project | Native widgets (GTK/Qt bindings): heavy, slow iteration, platform look/feel drift. Custom immediate UI: reinventing sliders/text input |
| 2026-12-11 | D-003 | **Grid stable-fluids** (dense 3D textures, semi-Lagrangian) over 2D sprites/particles | True volumetric fire/smoke + VDB path later; solver is well understood and GPU-parallel; matches renderer (same textures sampled by raymarch) | Sprite/2.5D particles: cheap but flat, can't export volumes, "fake" look ceiling. SPH fluids: wrong physics for gas/pyro at this scale |
| 2026-12-11 | D-004 | **Minimal dependency list**, each justified in `Cargo.toml` comments; initial intent: `wgpu`, `winit`, `egui`/`egui-wgpu`, `serde`+`serde_json`, `image` (PNG only), `pollster` (headless futures) | Fewer deps = faster builds, fewer supply-chain breaks, easier cross-platform CI; hand-roll arg parsing (avoid `clap` unless pain proves it) | Kitchen-sink crates (asset pipelines, `clap` derive trees, FBX SDKs): bloat + native-build failures on macOS/CI. Any new dep needs a log entry first |
| 2026-12-11 | D-005 | **Central `Params` struct serialized to preset JSON** (not binary project files) | One source of truth for GUI, CLI, presets, tests; diffable/reviewable presets; export reproducibility | EmberGen-style binary project: opaque, version-fragile, hostile to agents/tests |
| 2026-12-15 | D-006 | **Stay dense; sparse sim deferred** (issue #24 spike, `docs/SPARSE_EVAL.md`) | Dense VRAM/step costs measured (128³ ≈ 120 MiB fields, Jacobi-dominated step); tiled block-list would rewrite every pass including the global pressure solve and break the byte-identical/determinism invariant | (a) tiled block-list compute now: multi-week, highest risk, no demonstrated >128³ interactive need; (b) read-only sparse renderer alone: doesn't lift the sim ceiling |
| 2026-12-15 | D-007 | **Node graph = authoring layer over `Params`** (issue #14 spike, `docs/NODE_GRAPH_EVAL.md`): optional `graph` sidecar on the Preset file; nodes reference Params list indices; edges organizational only; compile = identity projection | Satisfies the ROADMAP gate (nodes compile *to* Params, never a second source of truth); headless renders pixel-identical with/without graph; panels keep working on graph-less presets | Graph-as-sim-model (second evaluator): duplicates Params semantics, breaks CLI parity and preset reproducibility |

Rules: never rewrite history — append overturning decisions as new rows
superseding the old ID. Code that contradicts a row without a superseding
row is a bug (fix code or write the row, with rationale).

---

## 5. AI Handoff

### Current status

> Placeholder — **see `DEVELOPMENT_LOG.md`** for what actually exists,
> what was verified, and measured perf. If it isn't in the log, it isn't
> done, whatever this roadmap hopes.

### Build / run / test (target commands once M0 scaffold merges)

```powershell
cargo run                    # GUI (window + viewport + egui panels)
cargo run --release          # GUI, optimized (use for any perf claim)
cargo test                   # unit tests (params round-trip, packing math…)
cargo clippy -- -D warnings  # must stay clean
cargo fmt --check            # formatting gate
cargo run --release -- --headless --preset presets/torch.json --frames 60 --out out/
```

These are *conventions to establish at M0*, not verified commands yet —
the repo was empty at decision time. First agent to scaffold: run them,
record real output in `DEVELOPMENT_LOG.md`, fix this section if reality
differs. Never paste a command here that nobody has executed.

### Conventions (binding)

- **Commits:** Conventional Commits — `feat(sim): …`, `fix(render): …`,
  `docs: …`, `perf: …`. One concern per commit; shader+host changes together.
- **Deps:** minimal (D-004). Propose before adding; justify in commit + log.
- **Shaders:** WGSL only, one pass per file in `src/shaders/`, pulled in via
  `include_str!`. No multi-hundred-line shader strings hidden in `.rs`.
  Every shader change = re-run the visual check for that pass.
- **Parameters:** everything user-tunable lives in `Params` (`src/params.rs`)
  with `#[serde(default)]`, documented units/ranges, and GUI+CLI parity.
  A knob that exists only in a shader literal is a defect.
- **Errors:** no `unwrap()` on user input/GPU paths — surface as UI status
  or CLI exit messages. Panics only for proven invariants.
- **Determinism:** seeded noise (`Params.seed`); same preset+seed+frames
  ⇒ same output. Note any backend nondeterminism in the log.
- **Perf claims:** measured (`--release`, GPU + res + grid stated) and
  logged; never eyeballed into this file.

### Known risks (watch these first)

| Risk | Why it bites | Mitigation / early signal |
|---|---|---|
| Pressure solve cost at 128³ | 2M cells × ~20–50 Jacobi sweeps = the dominant step cost; can sink interactivity | Jacobi count in `Params`; measure per-iteration ms at M1; options: fewer iterations + correction, red-black Gauss-Seidel, lower vel-grid res (future) |
| Apple Silicon / Metal limits | 3D texture sizes/formats, workgroup limits, unified-memory bandwidth differ from desktop GPUs; wgpu backend quirks surface late if CI is Win-only | CI includes macOS from M0; test smallest grid (64³) on Metal early; keep texture formats mainstream (`RGBA16F`/`R16F`) |
| egui viewport integration | Resizing/DPI, egui-wgpu texture lifetime, and render-pass ordering bugs present as flicker/black viewport | M0 exit explicitly covers resize storms; viewport texture recreated on resize, never per-frame |
| VRAM at 128³ | Ping-pong fields × several planes ≈ GBs before renderer allocations | Budget math in log at M1; quality profiles cap grid by adapter memory |
| Semi-Lagrangian diffusion | Plumes get mushy/look laminar at low res without vorticity+noise tuned together | Curl terms from day one (M1), not bolted on; visual check vs preset targets |
| Looping quality | Naive restart loop pops; seamless loops need blend/crossfade budget | Seamless mode shipped v0.11.0 (GPU snapshot + crossfade; measured seam mean abs diff 0.013, boundary frame hash-identical to frame 0); Repeat remains default |
| Export readback stalls | GPU→CPU readback per frame can dominate headless time | Batch/async readback if M4 profiling shows it; log export fps separately from sim fps |

---

## 6. Update Protocol (for every future agent/model)

1. **Append to `DEVELOPMENT_LOG.md`** (create it if absent) — never edit
   past entries. Entry format:

   ```markdown
   ## YYYY-MM-DD — <short title> (M<n>)
   - What: … (commits/files touched)
   - Why: … (roadmap item or problem it serves)
   - Verified by: <exact commands run + key output / perf numbers / screenshot note>
   - Follow-ups / risks found: …
   ```

2. **Tick checkboxes here** in the same change: `[ ] → [~]` when starting,
   `[~] → [x] <link/commit>` only when the log entry's verification exists.
   Update §2/§5 status lines if architecture or commands changed.
3. **Decisions:** new behavior that contradicts §4 gets a new decision row
   (next ID, today's date) *before or with* the code change.
4. **Deps:** any `Cargo.toml` dependency change needs a log entry saying
   why the minimal list (D-004) couldn't cover it.
5. Keep both files tight: roadmap = plan + decisions; log = evidence.
   If a claim has no evidence, it goes in neither as fact — mark it
   `[planned]`/`[~]` or as an open question in the log.

---

*End of roadmap. Next action: M0 scaffold (see `DEVELOPMENT_LOG.md` for
whether it has landed).*
