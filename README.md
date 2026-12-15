# Spectrum

**Real-time GPU volumetrics for flames and smoke — in Rust.**

Spectrum is a fast, lightweight alternative to tools like EmberGen for
designing fire and smoke effects. It simulates a true 3D stable-fluids
simulation on the GPU (velocity, smoke, fuel and temperature fields) and
renders it live with a raymarched volumetric renderer — every parameter
changes the result instantly, with no baking.

![Campfire preset](docs/images/campfire.png)

## Features

- **Real GPU fluid simulation** — semi-Lagrangian advection, buoyancy,
  vorticity confinement, curl-noise turbulence, and a Jacobi pressure
  projection, all as compute shaders over ping-ponged 3D textures.
- **Raymarched volume rendering** — front-to-back compositing, blackbody
  style fire ramps (inferno / ember / blue gas / toxic), smoke lit by an
  ambient + directional sun with self-shadowing, up to 4 point lights
  and nearby flame glow, noise erosion,
  ACES tonemapping.
- **12 built-in presets** — Campfire, Bunsen Burner, Torch, Bonfire,
  Chimney Smoke, Volcano Vent, Gas Flare, Twin Jets, Fireball,
  Ground Blast, Shock Ring, Nuke, all shipped as
  JSON in `presets/` with tags/categories, searchable in the UI and
  shown with thumbnails (`presets/thumbs/`, regenerated headlessly
  with `--dump-thumbs presets/thumbs`; `presets/index.json` is the
  pack manifest);
  your view/export preferences (floor, transparency, quality, FOV…)
  survive switching between them. Save your own as JSON in `presets/`
  (loaded automatically at startup).
- **Up to 4 emitters** with independent position, radius, fuel / smoke /
  temperature rates, swirl and shape (disc, sphere, box, cylinder or
  capsule, with height for the last three).
- **Force objects & colliders** — up to 8 point/vortex/line forces
  (attract, repel, curl a plume, or duct-blow along a segment) and 4
  analytic colliders (sphere/box/plane) that deflect the flow around
  solids. Colliders can also be *subtractive*: flagged smoke/flame
  (separate toggles) flows through and is removed on contact — the
  collider turns non-solid instead of deflecting the flow.
- **Resizable domain, per-face boundaries & object outlines** — the
  cubic domain edge is a preset field (2–32 world units, Simulation
  panel; object positions stay absolute world units), and each of
  the 6 faces can be Wall (legacy), Open (flow exits — Dirichlet
  pressure + exit sponge) or Reflect (mirror-fold advection).
  Viewport outlines for
  emitters, forces, colliders, point lights and the domain box —
  with arrows showing up-draughts, swirl, force directions and
  plane normals — overlay the volume (editor-only, never exported)
  and toggle in the Render panel.
- **Export** — PNG/JPEG/WebP/GIF/TGA snapshots, image sequences and
  flipbooks (with an in-app flipbook preview) from the UI, or fully
  scripted headless renders from the CLI (great for pipelines/CI). Camera poses save to
  JSON files (GUI buttons or headless `--camera`) for reproducible framing.
  A backplate reference image can be letterboxed under the volume in
  the viewport and composited into LDR exports (Render panel or
  headless `--backplate`).
- **Render passes & channel packing** — beauty, depth, smoke/flame
  masks, emissive and temperature passes selectable in the UI or
  with `--pass`, plus RGBA channel packing (e.g.
  depth/flame/smoke/alpha in one texture, `--pack`) for game-engine
  workflows. Scalar passes are raw 0..1 values, no tonemap.
- **EXR export** — linear HDR half-float OpenEXR (pre-tonemap,
  hand-written writer, no extra dependencies) for snapshots,
  sequences and flipbook sheets (`--format exr`), GUI included.
- **Variation wedging** — headless `--vary field=min,max
  --variations N` renders a seeded batch of parameter variations,
  each with a `preset.json` sidecar that reproduces it exactly.
- **OpenVDB export** — `.vdb` with density (smoke + flame), smoke,
  fuel, flame and temperature (Kelvin/1000, fuel-gated) grids, plus
  optional signed velocity_x/y/z grids. Axis preset (Blender Z-up
  default or Y-up), length-unit scale (m/cm) and a near-empty
  threshold are tunable in the UI/CLI (`--vdb-axis/-velocity/
  -unit-scale/-threshold`).
  Blender: assign the included `presets/spectrum-fire.blend`
  material (Principled Volume blackbody) to see flames — a bare
  drag-drop has no material in Blender, so fire colours are
  material-driven by design (see `docs/VDB_BLENDER.md`).
- **Performance metrics** — live GPU sim/render ms (timestamp
  queries), CPU %, RAM and estimated VRAM in the status bar.
- **Transparent rendering** — alpha = volume coverage for compositing
  (no background/floor), for PNG sequences, flipbooks and snapshots.
- **Blender-style navigation** — middle-drag orbit, Shift+middle pan,
  Ctrl+middle dolly, wheel zoom, numpad views, orthographic toggle,
  and a draggable view gizmo with 90° angle snapping.
- **Performance** — adaptive quality (raymarch steps and render scale
  trade against frame-rate, floored at a 1280×720 effective render so
  quality is consistent across monitors), resolution scaling, grid
  resolutions 48³–128³.
- **Timeline authoring** — keyframe any scalar parameter (linear /
  constant / smooth keys, with `K` buttons on emitter Rate and Flame
  intensity), animate emitters along Catmull-Rom paths with inherited
  path velocity, and choose Repeat (clean hard restart) or Seamless
  (GPU field crossfade into the saved loop start) looping. Tracks,
  paths and loop settings live in preset JSON; headless parity via
  `--keyframe FIELD@FRAME=VALUE`, `--path-key E@FRAME=X,Y,Z`,
  `--loop-mode` and `--loop-blend`.
- **VDB round-trip & snapshot cache** — import Spectrum-written VDBs
  back into the simulation (`--import-vdb`, GUI Import VDB) to resume
  from smoke/fuel/temperature/velocity fields; record per-frame field
  snapshots while exporting (`--cache-out` / GUI "Record while
  exporting sequence"), export cached frame ranges without
  re-simulating (`--cache-in --cache-frame/--cache-range`), resume
  stepping from any cached frame (`--cache-resume`), and scrub
  recorded frames in the GUI Transport timeline (RAM ring first,
  disk second; Step/Play resumes from the loaded frame). Caches are
  capped by a configurable MB limit and verified on load.
- **Explosions** — one-shot blasts (up to 2) with impulse/shock
  front, flash core, seeded vortex ring (mushroom) and delayed
  afterburn, all as total doses in preset JSON; deliveries are
  front-loaded (peak within the first substeps — no buildup) and
  noise-patched so fronts lobe chaotically. GUI Ignite-now button
  + keyframable impulse/doses. Four presets ship: Fireball,
  Ground Blast, Shock Ring, Nuke. Empty list = no dispatch,
  stock stream unchanged.
- **Colored smoke** (`--set colored_smoke=true` or the Smoke panel
  checkbox) — each emitter carries a smoke tint (`smoke_color`,
  GUI colour row / `--emitter-color N=R,G,B`) that advects with its
  plume, so differently coloured smoke can share one simulation.
  Off by default: no extra VRAM/passes, byte-identical renders.
- **Authoring primitives in Params** — camera FOV, sun direction,
  noise seed, scene FPS, loop length/mode and animation tracks are
  first-class preset fields (GUI + `--fov` / `--seed` / `--fps` /
  `--loop-frames` / `--loop-mode` / `--loop-blend` / `--keyframe` /
  `--path-key` / `--set` parity); defaults reproduce earlier releases
  bit-for-bit.
- **Cross-platform** — one `wgpu` backend reaches Vulkan/Metal/DX12:
  Windows, macOS (incl. Apple Silicon) and Linux on NVIDIA, AMD and
  Intel GPUs.

## Screenshots

| Campfire | Volcano Vent |
| --- | --- |
| ![Campfire](docs/images/campfire.png) | ![Volcano](docs/images/volcano.png) |
| Bunsen Burner | Chimney Smoke |
| ![Bunsen](docs/images/bunsen.png) | ![Chimney](docs/images/chimney.png) |

## Quick start

### Prebuilt binaries

Download the latest release for your OS from
[GitHub Releases](https://github.com/lrntz/spectrum-gen/releases) and run
`spectrum`.

**macOS (prebuilt `.dmg`, Apple Silicon / arm64 only):**

1. Download `spectrum-<version>-macos-arm64.dmg` — the prebuilt download is
   for Apple Silicon (arm64) Macs only; there is no Intel prebuilt yet
   (build from source below on Intel).
2. Open the `.dmg` and drag `Spectrum.app` onto the `Applications` shortcut
   in the disk image (or copy it to `/Applications`).
3. First launch only: the app is ad-hoc signed but **not yet notarized**
   (no Developer ID certificate yet), so Gatekeeper will warn. Right-click
   (or Control-click) `Spectrum.app` in Finder → **Open**, then confirm
   **Open**. After that first launch it opens normally. See
   [`docs/PACKAGING.md`](docs/PACKAGING.md) for signing/notarization status.

### Build from source

Requires a stable Rust toolchain (1.95+) and a Vulkan / Metal / DX12 GPU.

```sh
cargo build --release
./target/release/spectrum            # interactive app
```

| Platform | Notes |
| --- | --- |
| Windows | Vulkan or DX12 driver |
| macOS | Metal (prebuilt: Apple Silicon/arm64 only; Intel: build from source) |
| Linux | Vulkan driver; Wayland or X11 |

### Headless rendering

```sh
spectrum --headless --preset "Volcano Vent" --frames 120 \
         --width 1920 --height 1080 --out renders/volcano
spectrum --headless --preset campfire.json --snapshot still.png --warmup 300
spectrum --headless --preset campfire.json --frames 120 --fps 30 \
         --keyframe flame_intensity@0=1 --keyframe flame_intensity@60=5 \
         --path-key 0@0=4,0.2,4 --path-key 0@60=2,0.2,6 \
         --loop-frames 60 --loop-mode seamless --out renders/timeline
spectrum --help
```

## Controls

| Input | Action |
| --- | --- |
| Middle-drag | Orbit camera |
| Shift+Middle-drag | Pan (scene moves with the drag) |
| Ctrl+Middle-drag | Dolly zoom |
| Mouse wheel | Zoom (center) |
| Trackpad two-finger drag | Orbit (Shift = pan) |
| Trackpad pinch | Zoom |
| Numpad 1/3/7/9, 2/4/6/8, 5 | Views / orbit / ortho toggle |
| View gizmo (top-right) | Drag to orbit (snaps), click axis to snap view |
| `Space` | Play / pause |
| `R` | Reset simulation |
| `F` / `Home` | Frame camera |
| `S` | Save PNG snapshot |

## How it works

```
params --(uniforms)--> compute passes: forces -> divergence -> pressure
                       (Jacobi) -> gradient -> advect -> emitters
fields (3D textures) --> raymarch shader: fire ramp + lit smoke -> ACES
UI (egui) edits Params live; presets are JSON snapshots of Params.
```

- Simulation domain: 8×8×8 world units, floor at `y = 0`.
- Fields (rgba16float): velocity xyz; scalars = smoke, fuel, temperature.
- Dependencies are intentionally minimal: `wgpu`, `winit`, `egui`
  (+ wgpu/winit bindings), `pollster`, `serde(_json)`, `image`.

## Project docs

- [`ROADMAP.md`](ROADMAP.md) — vision, phases, decision log, handoff notes
- [`DEVELOPMENT_LOG.md`](DEVELOPMENT_LOG.md) — dated build log (AI-friendly)
- [`docs/UI_SPEC.md`](docs/UI_SPEC.md) — UI specification & design tokens
- [`docs/PACKAGING.md`](docs/PACKAGING.md) — per-OS builds & release process

## License

MIT — see [`LICENSE`](LICENSE).
