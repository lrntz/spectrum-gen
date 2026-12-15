# Development Log

Append-only, dated entries for humans and AI agents continuing this project.
Newest first. Each entry: what changed, why, and how it was verified.

---

## 2026-12-15 — Simulated mushroom cloud: Biot-Savart vortex ring (#35 follow-up 2)

Owner requirement: the Nuke mushroom must be *simulated*, not
emulated by tuned doses. The Gaussian-localised torus swirl was
replaced with a true vortex-ring velocity field:

- **Biot-Savart ring** (`explosion.wgsl`): the ring Δv is now
  Γ/(4π)·Σ(dl×r/|r|³) summed over 48 filament segments with core
  regularisation σ = max(1.8h, 0.22R). The full induced field
  emerges — axial jet through the ring interior, entrainment
  below, downwash outside, and the ring's self-induced translation
  (U ≈ Γ/4πR·(ln(8R/σ)−¼)). Circulation varies per segment
  (noise), so the ring wobbles/folds physically. The host converts
  the peak-swirl dose to circulation per substep
  (Γ_step = 2πσ·dv_ring, σ matched to the shader's).
- **Ring growth decoupled from the shock front**: ring radius now
  grows 0.8r → 1.28r over ~1.4 s on its own timescale instead of
  tracking the fast front to 1.65·R_front.
- **Nuke retuned over 8 visual iterations** (each round also
  caught a stale `presets/Nuke.json` shadowing the builtin —
  preset files are now regenerated every round): smaller initial
  bubble (r=1.3 at y=1.7), shell impulse cut so rise comes from
  buoyancy + ring self-propagation rather than the shock rocketing
  the top hemisphere, Open ceiling so the cap vents instead of
  pooling into a slab, dissipation tuned so the cloud clears
  within the 8 s loop.
- **Verified**: `cargo test` 115/115, fmt/clippy clean, 8 original
  preset hashes identical. Headless age series (640×360): instant
  flash → rising fireball → mushroom cap with overhang + stem
  column fully in-frame at ~2.2 s → grey cap venting through the
  open ceiling at 3.2 s → dissipated by ~7.8 s. Fireball, Ground
  Blast and Shock Ring re-checked under Biot-Savart (all intact).

## 2026-12-15 — Explosions immediacy/power pass + Nuke preset (#35 follow-up)

Owner feedback on the v2 batch: make explosions "even more powerful
and chaotic", immediate with little to no buildup, and add a nuke.

- **Envelopes front-loaded further**: impulse and flash-core now
  share one envelope — exponential decay with a 0.2τ smooth rise,
  τ = duration/4, 6τ window — peaking within the first substep or
  two (the core was a sin² bump peaking mid-duration; the impulse
  rose over 0.3τ with τ = duration/3). Ring-smoke window shortened
  (0.28τ/0.85 s → 0.22τ/0.7 s). Integrals still deliver the
  configured totals (test tolerances widened for coarse-dt
  midpoint sampling of the sharper core envelope).
- **Chaos**: `explosion.wgsl` gains a 3D value-noise patch field —
  shell Δv modulated 0.55–1.45× spatially, ring Δv modulated
  azimuthally 0.5–1.5×, core dose patched 0.55–1.35× — so fronts
  lobe and fold instead of expanding as analytic spheres.
- **Power ceilings raised**: impulse clamp 0..25 m/s, ring 0..14,
  shock speed 0..20, radius ..3.0, doses ..10 (GUI ranges synced);
  defaults strengthened; Fireball/Ground Blast/Shock Ring retuned
  hotter/faster (Fireball and Shock Ring now ignite at frame 8 —
  immediate on load; Ground Blast keeps its plume-first beat).
- **Nuke preset**: grid-128 airburst at y=2.6 (impulse 20 m/s,
  radius 1.5, ring 10, fuel 6 / smoke 3.6 / temp 2.0 doses) with a
  delayed secondary blast at frame 95, flash-light track, fast
  buoyant rise and a persistent cap; 10 s loop.
- **Verified**: `cargo test` 115/115, fmt/clippy clean, 8 original
  preset hashes identical; headless age series inspected —
  Fireball is a full-bright ball 1 frame after ignition and a
  lobed chaotic fireball by +4 frames; Nuke flashes instantly,
  forms a mushroom cap + stem with secondary fire under it, and
  (rates tuned so it doesn't pool into a ceiling slab before the
  loop point) dissipates through the cycle.

## 2026-12-15 — Design spikes: sparse sim (#24) and node graph (#14) phase 0

Docs-only batch closing the phase-0 acceptance criteria for both
issues; no code changes.

- **`docs/SPARSE_EVAL.md`** (decision D-006): measured dense costs
  (128³ ≈ 120 MiB fields; Jacobi-dominated step), compared tiled
  block-list compute / NanoVDB-style read-only renderer / stay-dense
  format tuning. Decision: stay dense; revisit tiled compute only
  on demonstrated >128³ interactive need or a proven 512³-virtual
  prototype matching dense field stats.
- **`docs/NODE_GRAPH_EVAL.md`** (decision D-007): graph as an
  authoring layer — optional `graph` sidecar on the Preset file,
  nodes referencing `Params` list indices, edges organizational
  only, compilation = identity projection onto `Params` (headless
  pixel-identical with/without graph by construction). MVP canvas
  UI specified as opt-in follow-up.

Follow-ups explicitly deferred with reasons (not attempted here):
GPU particles #22 (audit-scoped thin cut ≈600–1200 lines dominated
by render-format/EXR/transparent interactions; next batch after a
compute-expanded-sprite spike), glTF mesh import #18, compressed/
external VDB reading and per-channel VDB controls #20.

## 2026-12-15 — Per-face domain boundaries (#10): Reflect/Open variant pass set

The reverted v1 pass only undid soft-wall damping while pressure
and advection kept enforcing walls, so "Open" mostly didn't open.
v2 applies the boundary condition where the solver enforces it,
as a gated variant pass set (`src/shaders/boundary.wgsl`, own
superset layout; stock shaders untouched):

- `boundaryVel` (slot 1a) undoes legacy damping for non-Wall faces;
  `divergenceBc` uses ghost texels (Reflect: negated normal;
  Open: extrapolated); `pressureBc`/`gradientBc` make Open faces
  Dirichlet (p=0 at the face — the only way an incompressible
  projection lets flux leave) and keep Neumann elsewhere;
  `advect*Bc` triangle-folds backtraces at Reflect faces and
  sponges scalars at Open faces. Pressure is re-zeroed on BC-mode
  toggle (warm-start discontinuity).
- **Params**: `domain_faces: [DomainFace; 6]` ([x-,x+,y-,y+,z-,z-],
  serde-default all-Wall, omitted from JSON while all-Wall). GUI:
  six face combo boxes in the Simulation panel.
- **Verified**: `cargo test` 115/115 (BcUniform layout, faces
  round-trip/omission); fmt/clippy clean; 8 preset snapshots
  byte-identical; headless: Open ceiling on a 900-frame Chimney
  run vents ~12% of smoke mass vs Wall (thinner cap visible);
  mixed Open/Reflect faces stable over 400 frames with finite
  stats; Reflect floor changes near-floor flow stats on Campfire.

## 2026-12-15 — Simulation cache phase 2 (#23): RAM ring + GUI timeline scrubber

- **RAM ring cache** (`cache::RamFrameCache`): byte-capped
  (default 256 MiB, GUI "RAM MB" editor pref), oldest-first
  eviction, grid-guarded. Fed from the recorder's captured
  snapshot during GUI record-while-exporting (no second readback).
- **GUI timeline scrubber**: Transport gains a position-based
  slider + prev/next over the recorded frame indices (sparse-
  manifest safe — indices come from the manifest/RAM key set, not
  `0..count`), loading on change (RAM first, disk second, manifest
  cached across ticks). Loading pauses on the cached frame;
  Play/Step resumes stepping from it. Cache section shows ring
  occupancy. Live-play capture into the ring remains deferred
  (blocking readbacks need a perf study).
- **Seed/domain correctness**: GUI cache load adopts a mismatched
  recorded seed visibly (status note) instead of the redraw seed
  check wiping the loaded frame via `reset()`; domain mismatches
  warn. CLI scrub/resume adopt the manifest seed with a warning.
- **CLI traps fixed**: `--import-vdb`/`--cache-resume` now default
  warmup to 0 unless `--warmup` is explicit (previously a silent
  120-step warmup destroyed resumed state); `--cache-max-mb`
  honors small positive caps instead of silently defaulting to
  512 MiB.
- **Verified**: `cargo test` 113/113 (RAM eviction/replace/grid
  guard, small-cap honoring); fmt/clippy clean; 8 preset snapshot
  hashes identical; headless: `--cache-resume 5` without
  `--warmup` resumes at sim_frame 65 with fields intact through
  the (now zero) warmup; seed-mismatch adoption warning fires;
  `--cache-max-mb 0.5` records 0 frames with `truncated: true`.
  GUI scrubber is compile-verified only (owner test in builds/).

## 2026-12-15 — Explosions v2 (#35): impulse model replacing the reverted batch

The `d0abe78` batch (reverted at owner request) had sound plumbing
(gated passes, trailing packing, serde omission) but a wrong model:
a sustained radial acceleration with a delayed-peaking envelope
(zero at ignition, peak at `age == duration`), a ballooning
filled-ball deposition, and a slow linear front — a fog dome, not
a blast, with clock skew between live and export. v2 keeps the
isolation strategy and replaces the model:

- **Model**: one-shot Δv (integrated totals, fps/substep-invariant),
  front-loaded exponential impulse envelope, saturating-exponential
  (decelerating) front, compact-support shell profile (exactly zero
  beyond 1.65·R), flash-core sin² dose at a ballistically rising
  core, delayed afterburn reignition, and a seeded toroidal vortex
  ring (up inside, out at the top, down outside) that vorticity
  confinement grows into a mushroom. Ring smoke is deposited on
  the ring torus (a spherical shell dose was tried and filled a
  ball). Age derives from accumulated `sim_time`, so live play,
  headless export, cache restore and VDB resume integrate the
  same impulse; seamless loops wrap the age.
- **Params**: `explosions: Vec<Explosion>` (max 2, serde-default,
  omitted from JSON while empty) with total-dose fields (impulse
  m/s, ring m/s, fuel/smoke/temp doses, durations). Pure host fn
  `Params::explosion_state` drives both packing and the dispatch
  gate. Keyframes: full field evaluation + the energy subset
  offered in the picker/CLI. GUI: collapsed-by-default Explosions
  section with unit-labelled sliders and an "Ignite now" button
  (stamps `ignition_frame` from the live sim clock).
- **GPU**: new `explosion.wgsl` with its own layout (stock shaders
  and `SimUniform` untouched — the `object_forces` compiler-
  reassociation lesson). Velocity pass post-projection (slot 4c),
  scalar dose after the collider kill (slot 6c); neither dispatches
  while no blast is active.
- **Presets**: Fireball (airburst + point-light flash track),
  Ground Blast (plume blown out, emitter reignites via a rate
  track), Shock Ring (dust-ring showcase), all grid-96/12 pressure
  iters; `--dump-thumbs` now captures explosion presets ~40 frames
  after ignition.
- **Verified**: `cargo test` 112/112 (envelope integrals match
  configured totals at dt = 1/240…1/24, front deceleration,
  gating/legacy-JSON/clamp/animatable tests); fmt/clippy clean;
  all 8 original preset snapshots byte-identical; headless
  snapshots inspected at multiple ages for all three presets
  (flash → fireball → mushroom cap/stem; ground-blast reignition
  column; expanding dust ring).

## 2026-12-15 — Colored smoke (#25 phase 1): per-emitter advected tint field

Design per the #25 issue's "colored smoke first" iteration (option
(b) from the audit: dedicated tint textures, not a component-index
packing into the spare scalar channel — trilinear interpolation
makes indices smear at plume boundaries and cannot mix).

- **Tint field**: new `src/shaders/color.wgsl` (own bind-group
  layout; stock sim shaders untouched) with `advectColor`
  (semi-Lagrangian, no burn/decay — tint is normalised so density
  decay does not fade hue), `emitColor` (blends towards each
  emitter's tint by `injected/smoke_after`, mirroring the
  `sources.wgsl` shape falloff exactly), and `clearColor` (white).
  Dispatched at 6c (after collider scalar kill) and 7a (after
  sources), gated on `Params.colored_smoke` (default off). The
  passes only read vel/scalars and write the tint, so the fluid
  trajectory is provably untouched.
- **Params**: `colored_smoke: bool` (serde-default, omitted from
  JSON while off) + `Emitter.smoke_color: [f32;3]` tint multiplier
  (default white, omitted while white, clamped 0..=2). Keyframe
  evaluation accepts `emitter<N>.smoke_color.r/g/b` (not offered in
  the picker — v0.11.2 panel-revert discipline). CLI:
  `--emitter-color N=R,G,B` (repeatable; implies colored_smoke on)
  plus `--set colored_smoke=true` parity. GUI: "Colored smoke"
  checkbox in the Smoke panel + per-emitter "Smoke tint" colour row.
- **Render**: new binding 5 (tint texture, dummy-bound while off);
  when active, tint × global smoke colour tints the ambient/sun/
  point-light albedo only (flame-glow term untinted). Gated by the
  spare `misc.w` component — no uniform layout change.
- **Cache**: snapshot format v2 appends the tint field (4 u16/texel)
  only when recorded; colorless snapshots still write v1 files
  byte-identically, and v1 files load with an empty tint. Restore
  force-allocates the tint pair so scrub/resume reproduces the
  recorded look; seamless-loop snapshots/blend carry the tint too
  (blend.wgsl gained color bindings 7-9, dummy-bound while off).
  VDB gets no tint grids in phase 1 (documented; dye would not
  survive DCC round-trip meaningfully).
- **Verified**: `cargo test` 110/110 (legacy-JSON defaults, tint
  clamp, animatable tint components, snapshot v2 round-trip +
  v1 compat); fmt/clippy clean; all 8 shipped preset snapshots
  byte-identical before/after (SHA256); two cold smoke emitters
  (red `[1.4,0.25,0.2]` vs blue `[0.2,0.35,1.5]`) render visibly
  distinct plumes; field stats colored-on == colored-off exactly;
  recorded 12-frame tinted run scrubbed via `--cache-range 4-7`
  pixel-identical to the original sequence frames.

## 2026-12-14 — v0.11.3 (pending owner review): VDB import/resume (#20 phase 2) + snapshot cache/scrub (#23 phase 1)

Data-plane batch from open GitHub issues, after the explosions
batch was reverted. No simulation/render shader changes: field
formats and physics are untouched, so all defaults are
byte-identical.

- **VDB import/resume (#20 phase 2)**: new reader in `src/vdb.rs`
  for Spectrum's own uncompressed dense FloatGrid layout
  (`read_vdb` / `parse_vdb`): parses header, metadata, dense
  leaf buffers (inlined per grid, ends at `endPos`), detects
  Blender Z-up vs Y-up AffineMap and cell size, recovers
  dims/names/signed flag, rejects corrupt/truncated/compressed
  files with clean messages. `frame_snapshot_from_vdb` builds a
  GPU-ready snapshot: `smoke`/`fuel` raw, `temperature`
  un-scaled from the export's fuel gate, `velocity_x/y/z`
  un-swizzled per axis preset plus recomputed |curl| in vel.w
  (matches sources.wgsl), zero pressure. CLI `--import-vdb
  <FILE>` + `--import-frame <N>` (sim_time = N × frame_dt;
  use `--warmup 0` to resume); GUI row in the left Export panel
  ("Import VDB" restores fields, resets time, auto-adapts grid).
  Verified headlessly on Campfire 64³: export at frame 60 →
  import → snapshot **byte-identical** to the uninterrupted
  frame (both Blender and Y-up presets); one continued step
  tracks the uninterrupted run closely (smoke max 2.871 vs
  2.871, centroid/topY identical; small temp/pressure
  approximation expected from VDB's lossy temperature grid and
  no pressure).
- **Snapshot cache / scrubbing / resume (#23 phase 1)**: new
  `src/cache.rs` with a raw-half-float `FrameSnapshot`
  (`SPCSNAP1`, header + velocity 4ch + scalars 3ch + pressure
  1ch, x-fastest; bit-exact save/load) and a directory cache
  (`manifest.json` + `frame_%04d.spcsnap`, per-frame sim_frame/
  sim_time/frame_index/bytes/stats; round-trip stats verified on
  load; corrupt/truncated/missing files rejected cleanly).
  Engine gained `capture_frame_snapshot` (4-channel half readback
  + pressure) and `restore_frame_snapshot` (clears both
  ping-pong slots, uploads raw halves into slot 0, restores
  clocks + jitter phase). CLI: `--cache-out <DIR>` records every
  output frame while rendering/exporting (cap via
  `--cache-max-mb`, default 512, manifest marks truncation),
  `--cache-in <DIR> --cache-frame <N>` / `--cache-range A-B`
  render cached frames without simulation, `--cache-resume <N>`
  continues stepping from a cached frame. GUI: collapsed
  "Cache" section in the left Export panel (record-while-
  exporting toggle, dir, max MB, scanned frame count/size,
  scrub frame + Load, Scan). Verified on Campfire 64³ 12-frame
  run: scrub range 4–7 **pixel-identical** to baseline frames;
  resume from cached frame 5 → next 5 frames **pixel-identical**
  to baseline frames 5–9; cap truncation stops cleanly at the
  limit (16 MB cap → 3 frames); missing/corrupt cache errors
  exit 1 with actionable messages.
- **Verified**: `cargo test` 108/108 (new VDB reader round-trip/
  error tests, snapshot encode/decode/corrupt tests, stats
  test, manifest/recorder/cap tests, f16 encode/decode exhaustive
  round-trip); fmt/clippy clean; all 8 shipped preset snapshots
  byte-identical before/after. Package staged in `builds/` for
  owner test; no tag/release yet. Version 0.11.2 → 0.11.3.

## 2026-12-14 — v0.11.3 batch reverted at owner request

The explosions + per-face boundary batch (`d0abe78`, v0.11.3
pending) was reverted wholesale (`3671cf0`) after owner
testing: "Revert to last build version! This sucked ass".
Tree is back to the shipped v0.11.2 state (`cd0f63f` code +
`6f2c623` docs); no v0.11.3 tag was ever pushed. The batch
remains in git history (`d0abe78`) if it is ever wanted back.

## 2026-12-14 — v0.11.2 (shipped 2026-12-14): properties panel reverted to pre-expansion keyframing

Owner report: the properties panel was still broken after the
v0.11.0 follow-up that added keyframing to every property.
Reverted to the pre-`f4ef9b1` panel state, without removing
keyframing itself:

- **No automatic K buttons**: `slider_f32`/`slider_u32`/
  `color_row` are plain again; the label→field map, object
  anim-context tracking and per-slider K buttons are gone, as
  is the palette K button. The original `slider_f32_keyed`
  helper is restored for the only two inline K buttons that
  existed before the expansion: Flame intensity
  (`flame_intensity`) and emitter Rate (`emitter<N>.rate`),
  now queueing through the existing `queue_anim_key` plumbing.
- **Offered targets reverted**: the Animation panel picker and
  CLI `--keyframe` accept the original set (23 global scalars
  incl. `wind.x/y/z`, plus per-emitter
  rate/fuel/smoke/temp/swirl/radius/height).
  `is_animatable_field` gates new keys to that offered set.
- **Kept intact**: keyframe tracks, evaluation, Animation
  panel (picker, direct key editing, track list), path
  emitters, seamless looping — and broader-field evaluation
  plumbing, so existing tracks for colours/vectors/forces/
  colliders/lights/toggles still evaluate from preset JSON;
  they just can't be newly authored in the panel. Post-v0.11.1
  panel fixes (compact width, border-on-edge, panel tiling)
  are preserved; only the `f4ef9b1` UI/target expansion is
  undone.
- **Verified**: `cargo test` 101/101 (label-map test removed;
  params test now asserts the offered set and that broader
  pre-existing tracks still evaluate); fmt/clippy clean.
  Static audit confirms a single K-button widget used by
  exactly the two original call sites (GUI screenshot was
  blocked by the workstation lock screen at the time; owner
  tested the `builds/` package before approving release).
  Tagged v0.11.2 and published to GitHub Releases with
  Windows/Linux/macOS artifacts.

## 2026-12-14 — v0.11.1 follow-up (included in v0.11.1): inspector border follows the panel edge

Owner follow-up with a screenshot crop: a vertical border line
ran ~26 logical px inside the inspector, slicing the first
letters of labels ("Crid", "omain", "urn rate"), and did not
track the panel edge. Pixel scans plus egui 0.38 source found
three stacked causes, all fixed:

- **Displaced egui separator**: `Panel::right`'s separator is
  positioned from its response rect and landed inside the panel
  instead of on its outer edge. The inspector now uses
  `show_separator_line(false)` and draws its own 1 px border
  exactly on the allocated outer edge (`ui.clip_rect().min.x`
  at panel entry), full panel height, same grey as egui's idle
  separator.
- **Viewport clamp keyed to content rect**: the clamp used
  `inspector_rect.min.x - 8.0` (content edge minus a magic
  offset tuned for the old 12 px margin; after the margin
  change to 8 it landed on the fill edge and drifted with any
  future margin change, and missed 1–9 px overshoots). It now
  captures the allocated outer left edge and clamps
  `viewport.max.x` to it directly. The wgpu blit rect in
  `main.rs` is snapped by edges (min round, max floor) so it
  can never spill past the border at any scale factor.
- **Status bar drawn after the side panels**: its frame fill
  overshot ~34 px into the inspector (and left panel),
  painting over the bottom row's first glyph ("Burn rate" →
  "urn rate"; proven by temporarily tinting the fill red).
  Panels are now shown outermost-first (top → bottom → left →
  right → central) so they tile without overlap; the status
  bar spans the full bottom width as a side effect.
- Also: CollapsingHeader indent-guide lines disabled
  (`indent_has_left_vline = false`) and scroll-area edge fades
  disabled (`scroll.fade.strength = 0.0`) — both drew grey
  lines/washout right against inspector text.

Verified by pixel scans of screenshots at 1280×800 windowed
and 1920×1080 maximized: viewport gradient … | border 1 px |
panel fill … are exactly adjacent at every sampled row
(border column continuous over the full panel height), no
other vertical lines inside the panel, label first glyphs
intact, gizmo right edge clear of the border, and no
partially-eaten glyphs at the scroll bottom (status bar now
tiles below the panel). `cargo test` 100/101 (same
pre-existing CRLF preset-index failure); fmt/clippy clean.
Package rebuilt: `builds/spectrum-v0.11.1-windows-x64.zip`.
Tagged v0.11.1 and published to GitHub Releases with
Windows/Linux/macOS artifacts after owner test.

## 2026-12-14 — v0.11.1 (shipped 2026-12-14): compact inspector

Owner report: the properties (right inspector) panel was too wide
and crowded the viewport. After fetching v0.11.0 (49 commits),
the inspector is shrunk and its tightest rows stop relying on
panel width.

- **Geometry**: right inspector `default/min/max` 302/250/420 →
  264/232/352, inner margin symmetric(12,10) → (8,10). Lowering
  `max_size` also clamps an already-dragged-wide panel (egui
  stores the dragged size in session memory, which would mask a
  `default_size`-only change). Viewport gains 706 → 744 px at
  1280 logical window width and 306 → 344 px at the 880 minimum.
- **Slider rail**: `style.spacing.slider_width` set to 64 (egui
  default 100, previously unset) in `apply_style`, so standard
  slider rows keep label + rail + value + K button on-panel at
  the narrower default.
- **Rows that already overflowed at 302 px** (the root cause
  behind the `1821e2a` gizmo overlap): Animation field row,
  track header, track key rows and emitter path-key rows now use
  `horizontal_wrapped` instead of clipping inside the scroll
  area. Backplate path field 170 → 140 px desired width.
- **Docs**: `docs/UI_SPEC.md` §1.2/§1.4 corrected to the actual
  panel sizes (left 272/220/380, right 264/232/352) and
  `Panel::left/right` naming.
- **Verified**: `cargo fmt --check` and clippy `-D warnings`
  clean; `cargo test` 100/101 — the one failure
  (`shipped_preset_index_matches_builtins_and_files_exist`,
  CRLF working-tree file vs LF generator output) also fails on
  the clean v0.11.0 tree and is unrelated. Headless Campfire
  snapshot OK (RTX 3080). GUI screenshot @1920×1080: view gizmo
  clear of the inspector, K buttons visible on "Pressure
  iterations"/"Flame threshold", no viewport paint over panel
  text (pixel scan: panel edge x=1568, label pixels intact from
  x=1596; the nick beside "Flame" is egui's indent guide).
- **Package**: `builds/spectrum-v0.11.1-windows-x64.zip` staged
  for owner test. No tag / GitHub release until reviewed.
  Version bumped 0.11.0 → 0.11.1 (pending, following the
  v0.10.0 precedent).

## 2026-12-14 — v0.11.0 follow-up (included in v0.11.0): every numeric property keyframeable

Owner follow-up on #12: keyframing was reachable from the Animation
panel but K buttons only existed on emitter Rate and Flame intensity.
The target model and UI access are now expanded; the earlier v0.11.0
default-render gate still holds because all new tracks are empty by
default and static scenes are unchanged.

- **Expanded targets**: `ANIMATABLE_GLOBAL_FIELDS` now covers every
  safe, evaluated global numeric property — substeps, pressure
  iterations, buoyancy/vorticity/drag/turbulence, dissipation/burn/
  heat/smoke-yield, palette, all flame/smoke/sun/detail controls,
  exposure, FOV, `wind.x/y/z`, `sun_direction.x/y/z`,
  `background.r/g/b`, `smoke_color.r/g/b`, all 15
  `custom_fire_colors.<i>.<r|g|b>` channels, and boolean render
  toggles (`show_floor`, `show_bounds`, `transparent_background`).
  Indexed targets cover `emitterN.*` (enabled, position xyz, radius,
  height, rate/fuel/smoke/temp/swirl, path inherit),
  `forceN.*` (enabled, position, radius, strength, axis, half-length),
  `colliderN.*` (enabled, position, radius, size, normal, friction,
  subtract flags) and `lightN.*` (enabled, position, colour RGB,
  intensity, range). Structural/reset fields (`grid_res`,
  `domain_size`, `seed`, `fps`, loop settings), UI-only controls
  (`resolution_scale`, `raymarch_steps`, `auto_quality`,
  `show_object_outlines`, `time_scale`) and export-only VDB strings
  stay excluded because tracks are not evaluated by those code paths;
  this is documented in `--help`.
- **Value conversion**: booleans latch at >= 0.5; integer targets
  (substeps/pressure iterations/palette/raymarch steps) round then
  clamp; all other values go through the normal `Params::clamp()`.
  `field_value` returns 0/1 for booleans so the Animation panel and
  CLI see consistent values.
- **UI access**: `slider_f32`, `slider_u32` and `color_row` now draw an
  automatic `K` button whenever their visible label maps to an
  animatable field in the current object scope (`emitter2`, `force0`,
  `collider1`, `light0`). Colour rows queue R/G/B together; the fire
  palette combo has its own K. Labels for non-animatable controls
  (grid/domain/seed/loop/export) get no button. The Animation panel
  keeps the full scrollable field list plus direct key editing; the old
  special-case Rate/Flame K helper is gone.
- **Inspector overlap fix**: the wider inspector content exposed an
  egui panel-layout edge case where the central rect could extend
  ~21 px under the inspector, letting the top-right view gizmo paint
  over the flipbook/Simulation text. `AppState.inspector_rect` now
  stores the inspector's actual content rect each frame and the central
  viewport clamps its right edge 8 px inside it; gizmo, outlines and the
  volume blit stay clear. Verified with full-window screenshots before
  (gizmo overlapped the inspector) and after (clear gap, no clipping).
- **Verified**: `cargo test` 101/101 (2 new tests cover the expanded
  target set and label→field mapping); fmt/clippy clean. Unit-level
  evaluation checks wind/background/fire-colour/show_floor/
  pressure-iterations/palette/emitter-position/force-strength/
  collider-size/light-intensity and light-colour tracks while asserting
  base params stay untouched.
  Default all-8 preset hash gate is unchanged by construction (empty
  tracks) and will be re-run with the final package.

## 2026-12-14 — v0.11.0 (shipped 2026-12-14): timeline authoring — path emitters, keyframes, seamless looping

Batch from #8, #11, #12 and the #34 bug. All defaults (including
all 8 shipped preset files) render byte-identically to v0.10.0:
the packaged v0.10.0 exe and the new release build produced the same
SHA256 for every preset snapshot (warmup 300, 640×360, same GPU).

- **#8 path emitters**: `Emitter.path` is a serde-defaulted list of
  `{frame, position}` keys (max 64) plus `path_inherit_velocity`
  (default 1). `Emitter::sample_path` evaluates Catmull-Rom position
  and its analytic derivative; key endpoints hold, duplicate frames
  keep the last key, and positions clamp with the rest of `Params`.
  The engine packs the sampled position into the existing emitter
  row and puts `(path_velocity.xyz, inherit)` in the previously spare
  4th row — no `SimUniform` layout change. `sources.wgsl` drags gas
  toward the moving emitter velocity (`pathVel * inherit * fall * dt
  * 4`). GUI: per-emitter “Animation path” editor (frame/XYZ drag
  values, add-at-current-frame, clear, inherit slider), and viewport
  outlines follow the sampled path. Headless: repeatable
  `--path-key E@FRAME=X,Y,Z`. Verified: Campfire with
  `0@300=2,0.2,2 0@312=6,0.2,6 0@324=2,0.2,6`, warmup 330 produced
  a visibly curved smoke trail (snapshot mean abs diff 1.999 vs the
  stock plume); static emitters still hash-identical (spare row zero).
- **#12 keyframe tracks**: `Params.tracks` (`ParamTrack {field, keys}`,
  `Keyframe {frame,value,interp}`; serde-defaulted empty). Stable
  field names cover 23 global scalars (`flame_intensity`, `buoyancy`,
  `wind.x`, …) and `emitterN.rate/fuel/smoke/temp/swirl/radius/height`.
  Linear / Constant / Smooth (smoothstep) segments, endpoints hold,
  keys sort + dedupe (last wins), caps 64 tracks × 256 keys.
  `Params::evaluated_at(frame)` clones + applies tracks + clamps, so
  the authored params stay untouched; empty tracks return a plain
  clone. GUI: Animation panel (field picker, add-at-frame, per-track
  key editor, interpolation dropdown, remove) plus `K` buttons on
  emitter Rate and Flame intensity. Headless: repeatable
  `--keyframe FIELD@FRAME=VALUE`. Verified: emitter rate 0→2→0 on
  Campfire changed field stats as expected (smoke nonzero 189 at
  frame 30 vs 911 at frame 36; topY 0.19 vs 0.44), pulsing sequence
  differs from the static run; GUI screenshots show Animation (1)
  and a stored key.
- **#11 seamless looping**: `Params.loop_mode` (`repeat` default,
  `seamless`) + `loop_blend_frames` (default 12). Engine lazily
  allocates velocity/scalar/pressure snapshot textures (no extra
  VRAM when unused) and a dedicated `blend.wgsl` pass with its own
  bind-group layout; stock sim bind groups/passes are untouched.
  At cycle start the state is captured; the last N frames crossfade
  with `textureLoad` `mix(current, snapshot, t)` into the other
  ping-pong slots; at the boundary the snapshot is copied back
  exactly and `sim_time`/`sim_frame`/`frame_index` are restored
  (frame 0 jitter repeats). Config changes (length/mode/blend)
  re-arm from the current state; `Repeat` keeps the legacy hard
  reset. GUI: loop mode dropdown + blend slider; headless
  `--loop-mode` / `--loop-blend`. Verified with 24-frame Campfire
  runs (`--loop-frames 12 --loop-blend 6`): seamless frame 12 hash
  is identical to frame 0, frame 11 vs 12 mean abs diff 0.013,
  frame 11 == frame 23 (periodic); Repeat boundary diff 1.242 and
  frame 12 ≠ frame 0. No per-frame allocation; snapshot textures are
  fixed at grid size.
- **#34 removed the zoom-to-cursor checkbox** (it never changed
  behaviour): UI field/checkbox, wheel-ray code and the unused
  `CameraRig::zoom_toward_point` helper are gone; wheel/pinch always
  zoom on the orbit target, README updated.
- **CLI/UI plumbing**: `--loop-mode`, `--loop-blend`, `--keyframe`,
  `--path-key` documented in `--help`; `--set loop_mode=...` works;
  preset-switch preservation tuple now includes loop mode/blend.
  Presets regenerated with `--dump-preset all` (new fields
  explicit; no scene changes). Version 0.11.0 tagged and published to
  GitHub Releases with Windows/Linux/macOS artifacts.

**Verified**: `cargo test` 99/99 (87 baseline + 12 new), `cargo fmt
--all -- --check` clean, `cargo clippy --all-targets --all-features
-- -D warnings` clean, `cargo build --release`. All-8 snapshot
SHA256 gate against the packaged v0.10.0 exe passed. Headless QA
commands covered keyframes, paths, repeat/seamless loops and field
stats; GUI launched and screenshots reviewed for loop controls,
seamless helper text, Animation panel key insertion, K buttons and
the per-emitter path editor.

## 2026-12-14 — v0.10.0 (on main, release pending owner review): render passes + EXR, VDB options, preset thumbnails, wedging, backplate

Batch from #20 (phase 1), #16 (phases 1+2), #17, #26 (phase 2),
#13 (phase 2), #19 (phase 3), plus the #27 evaluation doc. All
defaults byte-identical to v0.9.0: all-8-preset snapshot SHA256
gate (warmup 300 @640×360, same GPU) passes after every feature
commit below, and the default VDB payloads are byte-identical to
a pristine v0.9.0 build outside the file UUID. `cargo test`
87/87 (75 baseline + 12 new), fmt/clippy clean.

- **#20 phase 1 VDB export options**: serde-defaulted `vdb_axis`
  (`blender_zup`|`yup`), `vdb_velocity`, `vdb_unit_scale`,
  `vdb_threshold` in Params (GUI Export section + headless
  `--vdb-axis/-velocity/-unit-scale/-threshold` + `--set` parity).
  Writer gained signed/threshold-aware sanitize (negatives were
  only survivable on signed grids — velocity components) and an
  identity-rotation Y-up AffineMap; velocity exports as three
  signed scalar grids swizzled into file-axis components
  (`(vx,-vz,vy)` Blender / identity Y-up, unit-tested). Verified:
  default file byte-identical to v0.9.0 (UUID aside); Blender 5.0
  headless loads Blender/Y-up/cm variants (cm file reports 0.08
  bounds — unit scale reaches the transform). Phase 2 (import)
  remains open under #20.
- **#16 render passes + packing**: `render_pass` (beauty default)
  and `pass_pack` channel sources in Params. The raymarcher
  accumulates absorbed-fraction-weighted distance/temperature
  and per-channel optical depths in the same march, guarded by
  `wantPass` so beauty is untouched. Scalar passes are raw 0..1
  pre-tonemap; emissive is flame-only radiance through the beauty
  exposure/ACES path. Packed RGBA matches standalone passes
  byte-for-byte (Blender-verified max diff 0.0); smoke-only
  Chimney flame_mask is identically black; depth is 0 outside the
  silhouette. GUI pass + 4 channel combos (preserved across
  preset switches per #29), headless `--pass/--pack` strictly
  validated (bad value exits 2). Switch cost unmeasurable
  (30f @720p headless: beauty 1.2s vs depth/emissive 1.1s).
- **#17 EXR (D-004 decision: hand-rolled, no crate)**: new
  `src/exr.rs` writes uncompressed scanline half-float EXR
  (precedent `src/vdb.rs`); GPU half bits pass straight through
  from the new `Rgba16Float` encode path (`encode_volume_exr`,
  linear HDR: exposure only, no vignette/ACES/bounds; pipeline
  format restored to LDR after each encode). Passes/packing ride
  the same path. Headless snapshot/sequence/flipbook-sheet EXR
  plus GUI snapshot/sequence (GUI flipbook+EXR rejected with a
  status hint — inspector previews u8 sheets). External
  validation caught a reversed magic constant pre-release
  (bytes now asserted literally in tests); Blender 5.0 loads all
  variants, flame core peaks R=2.75 at exposure 3 (PNG clips),
  channel order verified (argmax pixel warm R>G>B).
- **#26 phase 2 thumbnails + pack index**: `--dump-thumbs DIR`
  renders deterministic 320×180 PNGs for all built-ins (fixed
  warmup/camera; byte-identical on regeneration, verified) and
  writes `index.json` next to DIR (name/category/tags/file/thumb;
  shipped manifest drift-guarded by unit test). Preset rows show
  thumbs lazily with text fallback. Preset JSONs regenerated.
  Closes #26 (phase 1 shipped in v0.7.0).
- **#13 phase 2 wedging**: `--vary field=min,max` (validated
  numeric fields, repeatable) + `--variations N`; deterministic
  xorshift64* sampling seeded by base seed + index; each
  variation renders to its `varNN` folder (`$(variation)` token
  or append fallbacks for `--out/--snapshot/--vdb-out`) with a
  `preset.json` sidecar written BEFORE rendering. Rerunning a
  sidecar reproduces its frames byte-for-byte — which required
  `Engine::reset()` to also zero `frame_index` (it seeds raymarch
  jitter; loop restarts now render identical passes too:
  frame_30≡frame_60). GUI seed UI pre-existed; ranges stay
  CLI-side per the issue's "(and later ranges)". Closes #13.
- **#19 phase 3 backplate**: plate image (AppState path pref +
  Render-panel toggle; `SPECTRUM_BACKPLATE` env preloads for QA)
  composited under the transparent volume — GPU `blit_plate`
  pass in the viewport (letterbox-contain, edge-clamped), CPU
  linear-space composite for GUI captures and headless
  `--backplate` LDR exports (EXR ignores it, documented). A
  shader validation error (`var` vs `var<uniform>`) was caught
  by the GUI smoke launch and fixed pre-commit. Verified:
  composite unit tests, headless composite image, GUI
  screenshot (plate under live Campfire plume, status line).
  Closes #19.
- **#27 evaluation doc** (`docs/ALEMBIC_EVAL.md`): Alembic and USD
  both deferred with concrete revisit triggers (particles #22
  landed + a mature Rust writer; demonstrated USD workflow need
  + stable Rust USD). No code, no new deps.

Version bumped to 0.10.0; tag withheld pending owner review of
the `builds/` package.

## 2026-12-13 — v0.9.0 follow-up fix (pre-release): subtractive colliders are pass-through absorbers

Owner feedback on the first #33 cut: a subtractive collider still
deflected/blocked the flow like a solid, so subtracted smoke pooled
and mushroomed around the sphere instead of entering and vanishing.

- **Semantics change**: a collider with either subtract flag is now
  NON-SOLID. `collider_vel.wgsl` and `collider_scal.wgsl` (both
  dedicated passes, so stock shaders stay untouched) skip
  flag-bearing colliders entirely: velocity is never deflected,
  zeroed or friction-damped by them, and there is no interior
  scalar kill. Flagged channels still die in the 2-cell contact
  band (`collider_subtract.wgsl`, unchanged — band includes the
  interior). Unflagged channels also pass through untouched:
  solidity cannot be per-channel in this solver (one shared
  velocity field advects all scalars), so selective absorption is
  expressed only in the scalar removal. Documented in the field
  docs, shader headers, UI hint and README; overlap a separate
  plain collider if a solid boundary is wanted alongside.
- **Verified**: all-8 default hashes still identical to v0.8.0;
  plain (unflagged) collider render hash-identical to the
  pre-change capture (flag checks are inert when flags are false —
  no reassociation fallout). New matrix (Campfire, sphere r1.3 at
  y=3, warmup 600) vs none (nonzero 50725, topY 7.81) / plain
  (33389, topY 2.81): smoke-only → velocity and flame maxima
  exactly the no-collider values (flow truly untouched), smoke
  stripped at the band (nonzero 25142, topY 1.56 ≈ band underside),
  snapshot shows the flame column passing straight through the
  sphere with smoke gone above the base; flame-only → flame cut
  off at the sphere, cold smoke transits through (nonzero 41681,
  topY 5.44 vs plain 2.81 — no more mushroom deflection);
  both → absorber (nonzero 2294, only the sub-sphere base flame
  remains). `cargo test` 75/75, fmt/clippy clean. Supersedes the
  #33 bullet in the v0.9.0 entry below.

## 2026-12-13 — v0.9.0 (on main, release pending owner review): subtractive colliders, resizable domain, object outlines

Batch from #33, #32, #31 (the three newest issues, filed together
after v0.8.0). All defaults byte-identical to v0.8.0 (all-8-preset
snapshot SHA256 gate, warmup 300 @640×360, same GPU — including a
shipped-file load of the regenerated `presets/Campfire.json` and a
disabled-subtractive-collider render, both hashing to baseline).

- **#33 subtractive colliders**: per-collider `subtract_smoke` /
  `subtract_flame` booleans (serde-defaulted false; old JSON loads
  unchanged). New dedicated pass `collider_subtract.wgsl` after
  sources (stock shaders untouched — the pass-isolation rule):
  channels reaching the 2-cell contact band are zeroed — smoke →
  `s.x`, flame → `s.y+s.z` (fuel+temp, so no reignition; smoke
  passes on cold). Flags packed as a trailing `collider_flags`
  vec4-per-collider append (928→992 B, layout test updated);
  dispatch gated on any enabled flagged collider, so the default
  command stream is unchanged. GUI: two checkboxes per collider +
  overlap hint (emitter injection inside the band is scrubbed the
  same substep — documented in the shader header). QA (Campfire,
  sphere r1.3 in the plume): grid64 plain nonzero 33389/topY 2.81 →
  smoke-only 29718/2.56 (fuel/temp maxima unchanged); grid32 plain
  3962 → both 2897 with the smoke cloud visibly carved in
  snapshots, flame-only 3959 (smoke retained ≈ plain) proving the
  channel separation; disabled+flags ≡ no-collider hash.
- **#32 resizable domain**: `Params.domain_size` (serde default
  8.0 = former constant; clamp 2–32, sanitized first in `clamp()`
  so object ranges follow it; `Params::domain()` is the pack-site
  accessor for clamp-bypassing GUI edits). Sim/render shaders
  already took domain as a uniform — zero WGSL changes: cell and
  domain slots in `pack_sim_uniform`, `cam_right.w`, field-stats
  world-Y, and the VDB cell all feed from it. Camera:
  `Camera::default_for(domain)`, `CameraRig.domain` +
  `set_domain`, `clamp_goal(c, domain)` with the distance ceiling
  scaled as `max(40, 5·domain)` (identical at domain 8). GUI:
  Domain slider (Simulation panel); a change resets the sim in
  `redraw()` (world→cell mapping changed; no realloc) — domain is
  a scene field, deliberately NOT preserved across preset switches
  (#29 tuple). Object positions are absolute world units and are
  NOT rescaled (documented in UI + field doc). Headless:
  `--set domain_size=…` works via the generic override; default
  camera framing, VDB cell and stats follow the preset domain.
  Presets regenerated (`--dump-preset all`): additions only
  (`domain_size`, `show_object_outlines`, `point_lights`). QA:
  d16 topY 6.38 world (absolute semantics), d4 topY 3.97 ≈ ceiling,
  d100 clamps to 32 and runs; d16 VDB byte-size identical to d8
  (same grid; cell threaded); snapshots confirm framing at 4/16.
- **#31 object outlines**: editor-only egui overlay (never baked
  into snapshots/sequences — those paths hash-identical to v0.8.0
  prove it). egui paints after the volume blit, so outlines are
  visible through the volumetrics. Pure world-space segment
  builders replicate the sim shapes (disc ellipsoid radii incl.
  the 1.5h floor, box/cylinder/capsule, collider SDFs, light
  range cutoff) for the domain box, emitters, forces, colliders
  and point lights (enabled only; labels E/F/C/L). Direction
  arrows: emitter up-draught (+ swirl arc when swirl>0), point
  poles outward/inward by strength sign, vortex 270° arc +
  arrowhead in the `sign·cross(perp,axis)` sense (finite ends or
  domain-clipped axis line), line-duct arrow along the segment,
  plane patch + arrow along +normal into free space, light centre
  ticks. Projection inverts render.wgsl's ray construction
  (perspective near-clip per segment; ortho half-height =
  dist·tanHalf). `show_object_outlines` (serde default ON) joins
  the #29 preserved-prefs tuple. QA: unit tests (target→screen
  centre, behind-camera culled, ortho top edge, builders per kind
  incl. disabled→domain-only) + GUI screenshot of a test scene
  with every object type: emitter ellipsoids/arrows sit on the
  flames through the volume, collider/force/light glyphs correct.
- **Verified**: `cargo test` 75/75 (66 baseline + 9 new), fmt/clippy
  clean, release build; all-8 defaults byte-identical to v0.8.0;
  per-feature gates above. Version bumped to 0.9.0; tag withheld
  pending owner review of the `builds/` package.

## 2026-12-13 — v0.7.0 (on main, release pending owner review): preset library, camera files, GUI flipbook + inspector

Group from #26, #19 (Phase 2), #21 (all previously scoped; anchors
re-verified at v0.6.0 by sub-agents). Two INTENTIONAL default-render
changes this release, both quantified below; everything else is
byte-identical to v0.6.0.

- **#26 preset library Phase 1**: `Preset.tags`/`category`
  (serde-defaulted, always-emitted per repo style); built-ins assigned
  Fire/Gas/Smoke taxonomy + tags; pure `filter_preset_indices`
  (multi-token AND over name/description/category/tags) +
  `category_label`; UI search field + category chips + filtered rows
  (original indices preserved) + active-preset meta line.
  `--dump-preset all` materializes all 8 built-ins to `presets/*.json`
  (drift-guard test: shipped files must equal builtins). Bug fixes:
  `--preset <file.json>` now parses full Preset objects (shipped files
  previously fell back to defaults silently), `load_user_presets`
  full-Preset path now clamps + normalizes tags (was unclamped),
  `--dump-preset` clones whole presets (no metadata drop) and `all`
  no longer silently writes Campfire. **Intentional change**: shipped
  `Campfire.json` was stale (background [0.05,0.07,0.11] vs builtin
  [0.02,0.03,0.05] since v0.2.1); materialization refreshes it —
  repo-root Campfire background darkens, sim field stats verified
  identical. Thumbnails deferred to Phase 2 (recorded plan in issue).
- **#19 Phase 2 camera files**: `CameraFile` JSON (versioned; Option
  spherical fields so partial files override only what they specify;
  `eye` alias wins over spherical with target as pivot; fov/ortho).
  Canonical spherical export from the rig's CURRENT pose. `clamp_goal`
  extracted from `update()`; eye-inverse + yaw-wrap helpers.
  Headless `--camera` hard-fails on missing/corrupt files (silent
  fallback would render the wrong shot); precedence explicit
  --azimuth/--elevation/--distance > file > Camera::default, FOV
  layers --fov > file > preset/`--set`. Cli camera fields refactored
  to Option (deletes duplicated truncated-degree defaults). GUI
  import/export in Render section (path field, direct IO in draw;
  import wraps yaw to the short glide + clamps FOV). **Intentional
  change**: headless default framing now uses exact
  `Camera::default` radians (0.7/0.32) instead of truncated
  40.107°/18.335° — measured max 1 LSB on 1.3% of pixels, sim stats
  identical; a legacy-values camera file reproduces the old framing
  bit-for-bit (hash gate). Backplate (Phase 3) deferred.
- **#21 flipbook**: `FlipbookPacker` extracted from headless
  (incremental, validated pushes, padded-size cap with checked math;
  headless sheet+meta proven byte-identical vs v0.6.0 under controlled
  comparison — Torch builtin + legacy camera framing from a neutral
  CWD). GUI "Render flipbook" shares the sequence-export flow
  (fps/preset frozen at click; packer lazily created on first
  readback from authoritative offscreen dims; mid-export resize
  aborts cleanly, never panics; sheet always PNG). Inspector-lite at
  top of the inspector: downsampled (≤512px) tile-crop preview via
  stored TextureHandle (re-upload only on frame change), play/pause
  at frozen fps + scrub slider; sheet transfers in-memory at finish
  (no file-load inspector by design).
- **Verified**: `cargo test` 56/56, fmt/clippy clean, release build;
  7/8 preset hashes identical to v0.6.0 under legacy framing
  (Campfire differs only by the documented background refresh);
  per-feature gates (filter/merge/clamp/drift tests, camera
  precedence + error tests, packer unit tests + sheet-hash gate);
  GUI screenshot smoke (search/chips, flipbook preview section,
  Render flipbook button; GUI export click-flow follows the proven
  sequence plumbing — packer itself is unit- and headless-gated).
  Version bumped to 0.7.0; tag withheld pending owner review.

## 2026-12-13 — v0.8.0 (on main, release pending owner review): preset-switch prefs, image formats, line forces, point lights

Batch from #29, #30, #9 (completion), #15 (Phase 2). All defaults
byte-identical to v0.7.0 (verified all-8 hash gate).

- **#29 preset switching clobbered view/export prefs** (user report):
  `apply_preset` now preserves transparent_background, show_floor,
  show_bounds, auto_quality, resolution_scale, camera_fov_deg,
  background, exposure, fps and loop_frames across GUI preset
  switches. No built-in authors any of them (verified in shipped
  JSON), so taking them from presets only ever reset users to
  defaults. GUI-only by design — headless preset loading stays
  wholesale/deterministic. New ui.rs unit tests (preservation,
  take-semantics, A→B→A, out-of-range no-op).
- **#30 image formats**: `ExportFormat` dropdown (PNG/JPEG/WebP/GIF/
  TGA) replaces the TGA checkbox; CLI `--format` extended
  (jpg|jpeg accepted). Encoders dispatch explicitly (never
  extension-inferred): JPEG q90 alpha-stripped, WebP lossless, GIF
  256-colour stills at speed 10, TGA hand-rolled as before; flipbook
  sheet stays PNG. Snapshot extension now switches for every format.
  **D-004 note**: enabling `jpeg`/`webp`/`gif` features of the
  existing `image` dep (+3 pure-Rust transitive crates: image-webp,
  gif, color_quant; zune-jpeg/weezl already in lock) — no new
  top-level deps, no native libs, no CI platform risk. JXL has no
  viable pure-Rust encoder in image 0.25 (issue marks it
  not-necessary) and is intentionally not offered. Gates: magic-byte
  + decode-back unit tests (PNG/WebP exact, JPEG/GIF tolerance),
  rejection tests (encoders panic on length mismatch — validated
  upfront), headless sequences in all formats, default PNG unchanged.
- **#9 line forces**: `ForceKind::Line` (code 2.0) — directional duct
  along the finite segment `position ± axis·axial_half_len`,
  distance-to-segment falloff reusing the point profile, signed
  strength along/against axis. No packing/layout change (reuses
  axial_half_len slot; zero means degenerate point-jet vs vortex's
  infinite column — documented + labelled). QA: ±20 shreds a plume
  base (hurricane), ±6 blows it sideways flat, +3 upper duct gives
  the graceful bent-over plume; vertical duct stretches plume to
  ceiling; sign flip mirrors. Perf (headless warmup 3000 steps,
  RTX 4080 SUPER): grid64 0.433 vs 0.433 ms/step, grid128
  0.900 vs 0.900–0.933 (0 vs 8 enabled lines; ≤3.7% worst run,
  within timer noise). This closes #9's Phase-1 types; torus-ring
  geometry and splines remain future kinds.
- **#15 point lights (Phase 2)**: `Vec<PointLight>` (max 4,
  serde-defaulted empty) packed host-compacted into a trailing
  `RenderUniform` append (272→416 B, layout test; pack helper
  skips disabled/non-finite/bad-range since GUI bypasses clamp).
  Smoke-only windowed attenuation `(1−d/range)²` × HG phase ×1.6
  (sun scale), gated to occupied steps, no shadow march in v1
  (documented light leak; `point_meta.y` reserved). Single-variant
  pipeline held pixel identity at zero lights (all-8 hash gate incl.
  grid-96; disabled light == default) on Vulkan — dual-variant
  fallback documented in issue thread if a backend ever disagrees.
  Warm light visibly relights Chimney Smoke; 0-vs-4-lights headless
  sequence elapsed unchanged at timer resolution. Spot/skybox remain
  Phase 3.
- **Verified**: `cargo test` 65/65, fmt/clippy clean, release build;
  all-8 defaults byte-identical to v0.7.0; per-feature gates above.
  Version bumped to 0.8.0; tag withheld pending owner review.

## 2026-12-13 — v0.8.0 follow-up fixes (on main, pre-release): per-render export folders, status cleanup

- **Per-render output folders**: every GUI sequence/flipbook export
  now lands in its own timestamped subfolder
  (`sequence_YYYY-MM-DD_HHmmss` / `flipbook_…`, UTC, `-2` suffix on
  same-second collision) under the chosen export folder, so renders
  never overwrite each other. Headless `--out` unchanged (explicit
  user-chosen directory). Date conversion + uniqueness unit-tested.
- **Status bar**: preset clicks no longer put the preset description
  into the status line (user: "serves no purpose" next to the perf
  metrics) — status stays "Preset applied: {name}". The descriptive
  text still lives under the preset list where it belongs.

## 2026-12-13 — v0.6.0 (on main, release pending owner review): scene FPS + repeat loop, TGA export, force objects, colliders

Selected group from open issues #11, #17, #9, #10 (all Phase-1 scoped;
GUI flipbook/inspector #21, EXR half of #17, seamless loop blend,
per-face boundary modes and torus-ring forces explicitly deferred).
Every change gated on byte-identical defaults vs v0.5.0.

- **#11 scene FPS**: `Params.fps` (serde-default 60 = former cadence,
  clamp 12–240) + `frame_dt()` single source for headless dt, GUI
  sequence export and Step-once (GUI export clamp widened 0.066→0.25
  so fps<15 frames are not truncated); `--fps` flag now Option-style
  (explicit wins over preset/`--set`), flipbook metadata records the
  effective fps. `effective_substeps()` raises the substep count
  instead of clamping dt to 0.05 s (fps=12/substeps=1 previously ran
  at 0.6× speed); default path provably unchanged. Live GUI play
  stays wall-clock by design. Gates: `--fps 24`×48 steps ≡ 60×120 in
  sim time (2.00 s), stats within tolerance, `--set fps` parity.
- **#11 Repeat loop**: `Params.loop_frames` (0=off) + `Engine.sim_frame`
  step counter (CPU-only). GUI Transport toggle/slider + frame
  readout; `step_and_maybe_loop()` hard-resets at the bound for
  interactive/Step stepping, never during sequence export. Headless
  `--loop-frames` resets after the step following each Nth captured
  frame (raster + VDB branches); snapshot mode unaffected. Seam gate:
  frame_30≡frame_60, frame_31≡frame_61, frame_0≠frame_30 (warmup
  asymmetry is inherent to hard reset — documented, not hidden).
- **#17 TGA**: hand-written uncompressed 32-bit TGA (`encode_tga`,
  BGRA swap — the classic trap — unit-tested byte-exactly incl.
  header). `--format png|tga` headless (snapshot extension switches,
  flipbook sheet stays PNG) + GUI export checkbox frozen at export
  start. EXR deferred: needs an Rgba16Float pre-tonemap path and
  external-tool validation (no EXR reader in-repo); LDR-in-EXR would
  defeat its purpose. Gates: exact file sizes, header bytes,
  bad `--format` exits 2, default PNG hashes unchanged.
- **#9 force objects**: `ForceObject` list (max 8, serde-defaulted
  empty): point (finite-at-centre `1/(1+(d/r)²)`, signed =
  repel/attract) and vortex (axis column, `u·e^(1−u)` profile,
  optional axial half-length; torus ring reserved as future kind).
  Applied in a dedicated post-projection pass — measured that
  pre-projection application is mostly cancelled by the Jacobi solve
  for point fields. Strength clamp ±150/slider ±80: point forces
  fight incompressible projection every substep (bending a plume
  sideways takes ≈−120 in QA); vortex typical 1–4. QA: side-attract
  bends plume both directions, vortex curls both senses, cap.
- **#10 colliders**: `Collider` list (max 4): sphere/box/plane SDFs
  enforced in dedicated velocity passes (after forces and after
  advectVel — projection/advection leak otherwise) + scalar-kill
  pass (no ghost volumes). Inside = zero velocity; 2-cell surface
  band removes into-solid component + friction-damps tangential.
  Plane is a half-space (solid opposite the normal). Per-face
  boundary modes and debug rendering deferred. QA: sphere blocks
  and (offset) bends the flame, box slab deflects sideways, plane
  ceiling flattens plume top at y=6, friction 0≠1.
- **Bit-identity incident (read before touching pass shaders)**:
  the all-preset hash gate caught grid-96-only divergence
  (Bonfire/Volcano) after #9/#10 while grid-64 stayed exact.
  Bisected per commit (fps/loop clean); root causes were compiler
  reassociation from (a) embedding the force loop in gradient.wgsl,
  (b) a semantically-neutral `wp` hoist in forces.wgsl, and (c)
  collider call sites/helpers in forces+advect+sim_common —
  amplified chaotically over 600 substeps. Uniform growth alone
  (352→928 B) was proven innocent. Fix (`75ac5b7`): stock passes
  restored to v0.5.0 text; all new enforcement isolated in
  identity-when-empty dedicated passes. All 8 defaults byte-identical
  to v0.5.0 again. **Rule: new sim enforcement goes in its own pass,
  never embedded in stock passes, or the hash gate will (rightly)
  fail.**
- **Verified**: `cargo test` 39/39, fmt/clippy clean, release build;
  all-8-preset hashes identical to v0.5.0; per-feature QA matrices
  (above); GUI screenshot smoke (Scene FPS/loop controls, frame
  counter incrementing, TGA toggle). Version bumped to 0.6.0; tag
  withheld pending owner review of the `builds/` package.

## 2026-12-13 — v0.5.0 (on main, release pending owner review): emitter shapes, FOV/sun/seed Params, adaptive-scale fix

Selected small group from open issues #7, #13, #15, #19, #28 (all
Phase-1 scoped). Every change is gated on default renders staying
byte-identical to v0.4.3 (snapshot SHA256 at warmup 300, 640×360,
same machine/GPU).

- **#28 volumetrics resolution vs screen**: root cause was v0.4.3
  adaptive quality — frame cost scales with physical pixels, so
  high-resolution displays decayed furthest (steps→48, then render
  scale→0.30 floor, bilinearly upscaled) while 1080p displays never
  triggered it; the UI estimate still reported slider numbers and
  GUI exports inherited the decayed size. The sim grid and marcher
  are world-space with no window/DPI term (verified in code; headless
  output was always screen-independent). Fix: `adaptive_scale_floor`
  bounds the scale lever at an absolute 1280×720 offscreen minimum
  (unit-tested: Retina 3200×1800→0.40, 1080p→0.667, small→1.0);
  `PerfInfo.effective_scale` now feeds the AUTO badge and the
  Render-panel size estimate (with an "auto-quality reduced" note);
  GUI snapshot/sequence captures restore the slider scale;
  `ScaleFactorChanged` reconfigures surface+offscreen like `Resized`.
- **#19 Phase 1 FOV**: `Params.camera_fov_deg` (full vertical angle,
  default 50° = the former fixed 25° half-angle, bit-exact via
  `50*0.5==25`), `--fov` flag (wins over preset/`--set`), Render
  slider. The second hard-coded `tan(25°)` in wheel-zoom-to-cursor
  was lifted too; ortho height keeps its existing tan coupling.
  Gates: default and `--fov 50` hash-identical to v0.4.3; 20°/90°
  visibly telephoto/wide; `--fov banana` exits 2.
- **#15 Phase 1 sun**: `Params.sun_direction` (raw vector,
  serde-defaulted to the old literal; `--set sun_direction=[...]`
  parity; Sun dir X/Y/Z sliders). Appended as a trailing
  `RenderUniform` vec4 (layout pinned by unit test). Normalized on
  the host in f64 at pack time: runtime WGSL `normalize()` of the raw
  vector differed from the old compile-time-folded literal by ~1 ulp
  (measured: exactly 1 flipped pixel at 640×360), host f64 division
  is bit-identical. Zero/degenerate vectors reset in both `clamp()`
  and the pack site (GUI edits bypass `clamp()`). Point lights
  deferred to Phase 2 (per-sample direction/attenuation breaks the
  single-sun assumptions; the trailing vec4 is the runway).
- **#13 Phase 1 seed**: `Params.seed` (u32, default 0 = legacy
  texture). `generate_noise_texture(res, seed)` mixes the seed with
  murmur3 fmix64 (identity at 0, small-seed-safe; zero-state guard).
  Golden vector (first 32 bytes + checksum at res 16) captured from
  the pre-change generator pins seed 0 byte-for-byte. `Engine` stores
  the noise texture (it already had `COPY_DST`) and `set_noise_seed`
  rewrites it in place — no bind-group rebuilds. `--seed`/`--set
  seed=` parity (dedicated flag wins, like `--fov`); GUI uses a
  commit-gated text field (Enter/focus-loss) + redraw dirty-check
  that regenerates and resets once. Gates: seed 42 twice
  byte-identical, ≠ 43 and ≠ 1, `--set seed=42` == `--seed 42`,
  default == v0.4.3. Variations/batch export remain Phase 2.
- **#7 emitter shapes**: `Emitter.shape` string enum
  (`disc|sphere|box|cylinder|capsule`, serde default disc =
  legacy behaviour so old preset JSON loads unchanged) + `Emitter.height`
  for box/cylinder/capsule. Packed into the previously spare row-2
  uniform slots — no layout change. `sources.wgsl` computes a
  normalized distance per shape (~1 at the surface) feeding the same
  falloff curve; the disc branch is character-identical, verified by
  all 8 preset hashes matching v0.4.3. Per-emitter Shape combo
  (index-salted) + conditional Height slider in the UI. Visual QA:
  wide flat box = floor-hugging sheet, thin tall cylinder = straight
  jet, both clearly distinct from disc at equal radius; capsule uses
  correct segment distance (degenerates to sphere). `--set
  emitters=[...]` parity works; unknown shape strings error cleanly.
- **Housekeeping**: `params::is_in_app_bundle` cfg-gated
  (macOS-prod/test only) so `cargo clippy -- -D warnings` is clean
  on Windows/Linux too.
- **Verified**: `cargo test` 24/24, `cargo fmt --check` + clippy
  clean, release build; final all-8-preset snapshot hashes identical
  to v0.4.3 baselines; GUI launch smoke with `SPECTRUM_DEBUG_PERF=1`
  (1920×1009 window, 144 fps, steps 128 scale 1.00 — adaptor idle on
  this GPU). Version bumped to 0.5.0 on main; **tag/GitHub Release
  withheld pending owner review** of the `builds/` package.

## 2026-12-12 — v0.4.3: macOS/Metal performance pass

- **Diagnosis (Apple M4):** the GUI at native Retina window size
  (3024x1834) decayed 82 -> ~10 fps within ~25 s; sustained headless
  decayed 145 -> 49 fps over 28 s. A Metal System Trace showed
  per-encoder GPU times stable (not classic thermal clock decay) but
  drawable waits growing 19 -> 59 ms/frame: total work per frame at
  full Retina res + 120 Hz presentation exceeds the sustained power
  envelope, so queues back up. Headless splits: raymarch step count is
  nearly free (48->256 steps = +15%), cost scales with pixels
  (~5.3 ms/MP); sim dominates only at grid >= 96^3.
- **GUI/presentation (`src/main.rs`, `src/engine.rs`):** pin the Metal
  backend on macOS (wgpu can otherwise pick MoltenVK when a Vulkan
  loader is installed); cap windowed production at 60 fps via
  `ControlFlow::WaitUntil` pacing (120 Hz AutoVsync otherwise doubles
  power draw); adaptive quality now also adapts **render scale**
  (slider stays the ceiling, floor 0.30) after steps hit their floor;
  GPU timestamp resolves throttled to every 15th frame with lost
  (0,0) samples treated as missing; blit bind group cached per
  offscreen size instead of allocated per frame; `SPECTRUM_DEBUG_PERF=1`
  env logging added (fps, frame/sim CPU ms, GPU ms, steps/scale).
- **Raymarcher (`src/shaders/render.wgsl`):** light march 6 taps @0.22
  -> 3 taps @0.44 (same optical-depth integral), detail noise 3 taps
  -> 2, noise skipped entirely when detail=0, background floor skipped
  for opaque pixels. Field stats unchanged; screenshots identical.
- **Sim (`src/shaders/*.wgsl`, `src/engine.rs`, `src/params.rs`):**
  workgroup size 4^3 -> 16x4x4 (swept 4^3/8x4x4/8x8x4/16x4x4/32x4x2 on
  M4; all within a few %, 16-wide best measured); vorticity magnitude
  now stored in the previously wasted `vel.w` by `sources`, so
  `forces` loads |omega| neighbours directly (42 -> ~13 vel loads,
  fields/screenshots unchanged within noise); advectScalars centre
  velocity via exact texel load instead of a filtered tap; reset
  clear 8 passes -> 2 (identical result); default `pressure_iters`
  12 -> 6 (warm-started Jacobi converges temporally; A/B at 6 vs 12:
  grid128 wall -29%, field stats near-identical, screenshot
  identical; shipped `presets/Campfire.json` updated to match;
  Volcano keeps its explicit 28). Tried single-channel R16F
  pressure/divergence storage — wgpu/Metal rejects R16Float storage
  writes, reverted.
- **Measured after (same M4):** GUI sustained ~55 fps at scale 0.72 /
  steps 48-64 after 35 s (was ~10 fps); sustained headless 1800 frames
  28.5 s -> 15.0 s, plateau 49 -> ~98 fps. `cargo test` 13/13,
  fmt/clippy clean. Local test package in
  `builds/spectrum-v0.4.2-perf-macos-arm64/` (+ dmg/zip/SHA256SUMS).
- **Status:** owner tested ("performance seems excellent") and asked
  for the release; shipped as **v0.4.3** (version bump + tag). The
  shader/sim changes are in the shared WGSL codebase, so Windows/Linux
  builds get them too (Metal backend pinning is macOS-only); GUI
  adaptive scale is inherited by GUI snapshot/sequence exports, while
  headless exports always use their explicit settings.

## 2026-12-12 — v0.4.2: issue #6 reopened fix — usable macOS .dmg

- **Why reopened (no reason recorded on the issue):** the v0.4.0/v0.4.1
  `.dmg` was well-formed, but on a real Mac (Apple M4 test) the shipped
  `Spectrum.app` had only the linker's adhoc signature: no
  `_CodeSignature`, `codesign --verify`/`spctl` failed with "code has no
  resources but signature indicates they must be present" (the
  "damaged app" Gatekeeper failure). Bundled presets sat in
  `Contents/Resources/presets/` where the code never looked (it searched
  `<exe-dir>/presets` = `Contents/MacOS/presets`), and preset-save /
  snapshot / VDB / sequence exports were CWD-relative (arbitrary or
  read-only for a Finder-launched app).
- **Code (`src/params.rs`, `src/main.rs`, `src/ui.rs`):** preset search
  now includes bundle `Contents/Resources/presets`; when running inside
  a macOS `.app`, saves/exports go to
  `~/Library/Application Support/Spectrum/{presets,exports}` (dev/CLI
  behavior unchanged: `./presets`, `./exports`). Snapshot/VDB export dirs
  are now created before writing. Also fixed the macOS unused-`cores`
  warning in `process_cpu_ram` (cfg-gated to Windows/Linux). Two new
  bundle-path unit tests pin the Resources resolution.
- **Packaging (`.github/workflows/release.yml`, `docs/PACKAGING.md`,
  `README.md`):** bundle is ad-hoc codesigned
  after assembly (`codesign --force --deep --sign -`) and verified;
  DMG gains an `Applications -> /Applications` drag shortcut; stale
  hardcoded fallback version
  removed (step fails if no version can be derived); release workflow
  now mounts the finished DMG and hard-fails on bad codesign, plus a
  best-effort headless smoke run from `CWD=/`. Still **not notarized**
  (no Developer ID certs/secrets exist) — docs/README say
  right-click → Open on first launch, and prebuilt is arm64-only
  (Intel claims corrected).
- **Verified on Apple M4 / macOS (this machine):** `cargo test` 13/13,
  `cargo fmt --check` + `cargo clippy -- -D warnings` clean. Local
  package built in the previous manual convention:
  `builds/spectrum-v0.4.1-macos-arm64/` (+ `.dmg`, `.zip`,
  `SHA256SUMS`). `hdiutil verify` VALID; mounted DMG:
  `codesign --verify --deep --strict` OK, headless render from `CWD=/`
  loads the shipped `Campfire.json` from bundle Resources (sky pixel
  identical to bare binary run in repo: RGB(68,88,119)); sim stats match
  the known-good anchors (centroidY 3.41, topY 6.69 @300 warmup).
  GUI `open` launch of the bundled app stays alive (terminated cleanly
  after test). `spctl` still reports rejected (adhoc, not notarized) —
  expected until a Developer ID identity exists.
- **Status:** owner tested the `builds/` package on their Mac ("the new
  app seems to work now") and asked for the generated app icon to be
  removed (done: no `.icns` shipped, no `CFBundleIconFile`); package
  rebuilt and re-verified without it. Released as **v0.4.2** (version
  bump + tag) after that test.

## 2026-12-12 — v0.4.1: static-camera banding fix + VDB flames in Blender

- **March-step contour banding** (user screenshot): rings appeared
  after idling on a static camera and vanished temporarily when
  changing raymarch steps. Root causes: sin-based jitter hash
  (neighbour-correlated; f32 `sin()` precision collapses as the
  frame counter grows), hard `max()` erosion clamps creating a
  sharp density iso-surface, and segment-start sampling. Fixed with
  a PCG integer hash, midpoint sampling, soft `smoothstep` density
  edges, and auto-quality step floor 32→48. Verified close-up:
  rings gone at 48/128 steps.
- **VDB flames (#1 reopened)**: investigation (`docs/VDB_BLENDER.md`,
  Blender 4.5+5.0 experiments) proved drag-drop creates *no
  material* and defaults render density grey with blackbody off —
  no grid combination can show fire colours on a bare drop.
  Fixes on our side: `density` already includes flame density;
  added a `flame` grid (Volume Info → Emission route, works in
  both Cycles versions); temperature grid rescaled to **Kelvin/1000**
  (Blender's PV Temperature *Attribute* path multiplies by 1000 —
  our previous 0–2400 values became 2.4 MK and blew out white).
  Shipped `presets/spectrum-fire.blend` (Principled Volume:
  Density Attribute=density, Temperature Attribute=temperature,
  Blackbody Intensity 0.6) — validated by Cycles renders in both
  Blender 4.5 and 5.0 showing the orange flame core in grey smoke.
  Vec3 `color` grids deliberately not emitted (black in 5.0 Cycles).

## 2026-12-12 — v0.4.0: GitHub issues #1–#6 addressed

- **#1 VDB flames**: density grid is now smoke + flame density
  (fuel×heat shaped like the renderer), plus separate `smoke`,
  `fuel`, and fuel-gated Kelvin `temperature` grids. Blender 4.5
  re-validated: density-only render shows the dense flame core;
  blackbody wiring documented in README.
- **#2 Trackpad (Mac)**: two-finger drag (PixelDelta) orbits,
  Shift+two-finger pans; pinch zoom already existed. Mouse wheel
  (LineDelta) still zooms. Also benefits Windows precision touchpads.
- **#3 Performance metrics**: GPU timestamp queries (sim/render ms,
  feature-gated with graceful fallback), process CPU % + resident
  RAM (Windows GetProcessTimes/GetProcessMemoryInfo, Linux /proc;
  other platforms show "—"), estimated field VRAM — all live in the
  status bar. Fixed at bring-up: resolve buffer needs QUERY_RESOLVE.
- **#4 Custom flame color**: palette index 4 "Custom" with five
  colour-picker stops (coolest→hottest), packed into the render
  uniform; verified with a purple ramp render.
- **#5 Viewport globe**: restyled to Blender's axis-bubble gizmo
  (lettered endpoint discs, hollow negative rings, centre dot),
  more compact (r=40). Drag-to-orbit with snapping and click-to-snap
  from v0.3.0 retained and re-verified.
- **#6 .dmg**: macOS release now builds Spectrum.app (Info.plist,
  com.lrntz.spectrum) and ships `spectrum-vX.Y.Z-macos-arm64.dmg`
  instead of the tarball (sub-agent workflow change, plutil-linted
  in CI).

## 2026-12-11 — v0.3.2: invert pan (up/down, left/right)

Per user feedback ("invert pan controls as well, up-down,
left-right"): both axes of `CameraRig::pan` flipped — Shift+MMB /
right-drag right now moves the view left (scene shifts right with
the drag); drag down moves the view up, drag up moves it down.
Still pure screen-plane motion (right/up only, never forward).
Orbit untouched (grab-style on both axes since v0.2.3/v0.3.1).
Regression test `pan_both_axes_inverted_vs_drag` pins both signs
plus the zero-forward property. Verified by `cargo test` + fmt/clippy
clean + release build packaged to `builds/spectrum-v0.3.2-windows-x64/`
(+ zip, SHA256SUMS); packaged exe headless snapshot smoke-tested OK.

## 2026-12-11 — v0.3.1: invert vertical orbit (rotate up/down)

Per user feedback ("invert rotating camera up and down"): the pitch
sign in `CameraRig::orbit` flipped — MMB drag down now rotates the
view down (camera orbits up, pitch increases); drag up reverses.
Vertical is now grab-style like horizontal has been since v0.2.3.
Pan (Shift+MMB) unchanged. Numpad 2/8 and the view-gizmo drag share
`orbit()`, so they follow the new vertical convention automatically.
Regression test `orbit_vertical_drag_down_raises_pitch` pins both
axes' signs. Verified by `cargo test` (10 passed) + fmt/clippy clean
+ release build packaged to `builds/spectrum-v0.3.1-windows-x64/`
(+ zip, SHA256SUMS); packaged exe headless snapshot smoke-tested OK.

## 2026-12-11 — v0.3.0: OpenVDB export, transparent rendering, view gizmo, export parity fixes

- **OpenVDB export** (`src/vdb.rs`, spec in `docs/OPENVDB.md` derived
  from OpenVDB v12.1.0 sources): hand-written minimal uncompressed
  FloatGrid writer (file v224, COMPRESS_NONE, tag-6 buffers,
  topology/buffers phase split, AffineMap with baked Y-up→Z-up
  rotation, creator deliberately not "Houdini…"). Three grids per
  file: density (smoke), fuel, temperature. Blender-first transform
  choice is documented in OPENVDB.md §5c/§9 (Houdini users rotate
  the object −90° about X). Escape: `--vdb-out file.vdb` (single) or
  a directory (per-frame `frame_%04d.vdb`); UI button exports the
  current frame to `exports/volumetric_<ts>.vdb`.
  **Validated end-to-end in Blender 4.5**: imports without errors,
  world bounds exactly the rotated 8-unit domain, and a Cycles
  render through a Principled Volume shows the upright smoke plume.
  (Blender 5.0's Python volume API changed; the file format is
  identical.) Byte-exact layout test for the spec's 64³ worked
  example (1,272,014 bytes, offsets 165/190158/1272014).
- **Transparent background**: `Params.transparent_background` (+
  `--transparent`): shader skips background/floor/vignette/bounds,
  outputs alpha = 1−transmittance (packed in `RenderUniform.misc.z`).
  Verified: corner pixels A=0, plume core A≈196.
- **View gizmo**: Blender-style orientation sphere (top-right of
  viewport) — drag to orbit with 90° angle snapping (0.12 rad
  threshold), click an axis tip to snap to that view, ORTHO badge
  when ortho is active. Camera passed into `ui::draw`.
- **Export/viewport parity** (audit-driven): the big one — windowed
  exports read back the BGRA surface-format offscreen as if RGBA,
  swapping R↔B in every PNG (headless unaffected). Windowed
  offscreen is now always `Rgba8UnormSrgb`. Also: steps + camera
  frozen at export click, fixed 1/60·ts timestep during windowed
  export (was wall-clock), readback stall no longer leaks into dt,
  headless camera defaults now exactly the windowed defaults
  (40.107°/18.335°), `--steps` clamped 16–384, flipbook fps default
  60. Verified via windowed UI: 120-frame PNG sequence, first frame
  flame pixel R−B=+157 (orange, was blue-channel-dominant).
- **Removed the hint pill** at the bottom of the viewport (its
  fixed-width dark bar showed behind only the middle of the text).

## 2026-12-11 — v0.2.3: invert horizontal orbit

Per user feedback ("invert rotate left and right and you're good"):
`CameraRig::orbit` yaw sign flipped — MMB drag right now rotates the
view right (camera orbits left around the target); drag left reverses.
Pitch (up/down) unchanged. Numpad 4/6 share `orbit()` so they follow
the mouse convention automatically (6 = rotate right, 4 = rotate
left). Verified via camera debug log: drag right yaw 0.70→−0.06,
drag left yaw →1.17, target/dist/pitch untouched; screenshot grid
rotation is the mirror of v0.2.2's.

## 2026-12-11 — v0.2.2: left button no longer moves camera; pan axis bug fix

User spec: LMB must not rotate the camera; Shift+MMB pans the camera
up/down/left/right with the mouse (screen-plane only, never forward).

- **Removed all left-button camera gestures** (orbit/pan/dolly).
  Viewport navigation is now MMB-only (+ wheel/pinch, numpad,
  right-drag pan convenience retained).
- **Root-cause bug in `CameraRig::pan`**: it destructured
  `basis()` as `(right, up, _)` but `basis()` returns
  `(forward, right, up)` — horizontal pan was actually moving the
  camera forward/back and vertical pan sideways. This caused the
  original "pan moves forward / inverted" reports. Fixed to
  `(_, right, up)` with camera-centric signs:
  target += (dx*right − dy*up)·s — mouse right → camera right,
  mouse up → camera up, etc.
- Verified via env-gated camera debug log
  (`SPECTRUM_DEBUG_CAMERA=1` prints drag kind + goal state):
  drag right → target +2.09x/−1.76z (pure +right, y unchanged);
  drag up → +2.60y (pure +up); drags reverse exactly; LMB drag
  produces no camera movement. Screenshots confirm scene shifts
  opposite the camera motion with grid angle unchanged (pure pan).

## 2026-12-11 — v0.2.1: Blender camera direction fixes

User feedback: v0.2.0 navigation was grab-world style, not Blender.
Fixed to Blender's camera-centric convention:

- **Pan (Shift+MMB)**: pure screen-plane translation along right/up
  (never forward/back), camera moves with the drag — drag right →
  view moves right, scene shifts left; drag up → view moves up.
  Both axes were inverted before. Pan speed corrected to ~1:1
  (0.0016 → 0.0010 × dist per px; was ~1.6× too fast).
- **Orbit (MMB)**: same convention flip — drag right orbits the
  camera right around the target, drag down orbits it downward.
  Numpad 2/4/6/8 mapping unchanged by the flip.
- **Wheel zoom**: now zooms to the **center** by default (Blender
  default); zoom-to-cursor remains as an unchecked-by-default
  Render-section toggle. Pinch gesture follows the same setting.

Verified with synthetic input against a clean process (an earlier
stale process confused the first test — always kill all `spectrum`
instances first): debug event log confirmed Shift+MMB selects Pan,
a 678px rightward drag panned the plume out of frame left with the
grid angle unchanged (pure translation), and wheel zoom at an
off-center cursor kept the plume centered while enlarging it.
Also reverted the v0.2.0 background default brightening
([0.05,0.07,0.11] washed out the studio look) to [0.02,0.03,0.05]
and floor tint 0.35→0.15.

## 2026-12-11 — v0.2.0: preset dedupe, slider responsiveness, big resolutions, Blender camera

User-reported issues addressed:

- **Campfire ×3 in preset menu** — root cause: built-in + user file +
  the same `presets/` dir found via both CWD and exe-dir search paths.
  Fix: search dirs deduped by canonical path, user presets deduped by
  name, and `params::all_presets()` merges user presets as *overrides*
  of same-named built-ins (single list everywhere: UI, headless,
  `--dump-preset` now prefers the built-in so shipped files refresh).
  Regression test `preset_names_are_unique_after_merge`.
- **Sliders felt dead** — audit traced every control to its shader
  (packing verified correct; no dead uniforms). Causes were shader
  clamps/saturation and two `main.rs` overrides. Fixes: auto-quality
  now syncs to the steps slider on change, starts from the preset's
  steps (was hardcoded 128), thresholds re-centred on vsync
  (20 ms down / 17.5 ms up); resolution-scale clamp aligned at 2.5×;
  turbulence retuned (cell-sized stencil in q-space, amplitude ∝
  scale, speed ×~6, clamp 20, UI 0–4); vorticity replaced with the
  normalised Fedkiw form (clamp 8) — the old h² term was ~0.01 accel
  in smooth flow; fuel dissipation ×3 in-shader to compete with burn;
  swirl ×2; flame threshold ×0.6→×1.6 erosion; flame-bias remap;
  self-shadow march strengthened; ranges compressed where travel was
  wasted (drag 0–1 default 0.30, pressure iters 0–24 default 12,
  dissipations, detail scale 0.5–6, emitter temp 0–1.5). Verified with
  new `--set key=value` headless overrides: buoyancy=0 pools the plume
  on the floor (centroidY 2.95→0.26), turbulence=4 tears it apart,
  wind=[3,0,0] bends it — all clearly visible.
- **Resolutions**: grid options extended to 160/192/256³ (256 = the
  wgpu 3D-texture limit) with VRAM/pass-cost warnings in the UI
  (7 field textures × res³ × 8 B; 256³ ≈ 940 MB — 192/256 alloc +
  step verified headlessly). Render scale now 0.25–2.5× with a live
  "≈W×H px" readout and >4096px warning; headless validates against
  the adapter's texture limit with a clean error (verified: 4096×1152
  renders, 9000px rejected, no panic).
- **Blender camera**: middle-drag orbit, Shift+middle pan,
  Ctrl+middle dolly, wheel/pinch zoom-to-cursor (toggleable), numpad
  1/3/7/9 views, 2/4/6/8 orbit, 5 ortho toggle (parallel-ray path in
  the raymarcher), Home/Numpad. frame domain. Left-drag orbit and
  right-drag pan retained for trackpads. Verified by synthetic input:
  MMB drag orbits, numpad-7 gives a top view. Hint pill updated.

## 2026-12-11 — Round 2: smoke self-shadow, flipbook export, v0.1.0 release build

- **Smoke self-shadowing**: 4-step light march toward the sun direction
  in the raymarcher, blended by new `Params.smoke_shadow` (0..1, serde
  default 0.7 so older preset JSONs still load — covered by a unit
  test). Packed into the previously unused `viewport.w` uniform slot.
  Smoke emission factor 1.3 → 1.05 after review showed optically thick
  columns blowing out to white.
- **Flipbook export** (headless): `--flipbook [--flip-cols N] [--fps N]`
  packs the sequence into `flipbook.png` (row-major tiles) +
  `flipbook.json` metadata in the `--out` dir. In-memory cap 768 MiB
  with a clear error. Verified: 16-frame 4×4 sheet @480×270.
- **Preset tuning from visual review**: Bunsen/Torch/Chimney/Gas Flare
  emitters widened (narrow discs ≲0.5 world pool on the floor — see
  round-1 note 4), Chimney made warm+buoyant with darker smoke colour,
  Volcano smoke reduced, default buoyancy 5.5 / burn rate 1.05 for
  taller flames.
- **Perf** (RTX 4080 SUPER, headless incl. readback+PNG): 30 frames
  @1280×720 grid64/128 steps ≈1.0 s; Bonfire grid96/256 steps ≈1.2 s;
  grid128/384 steps 10 frames ≈0.6 s. Windowed: 144 fps (vsync-capped),
  sim CPU ≈0.6 ms/frame at 64³.
- **Release build reviewed**: `cargo build --release` (11.4 MB exe),
  packaged to `builds/spectrum-v0.1.0-windows-x64/` + zip +
  SHA256SUMS. The packaged exe was run headless (snapshot) and
  windowed (5 s smoke test, alive) — no bugs found in this pass beyond
  the smoke-brightness tweak above. README images in `docs/images/`
  are rendered by the packaged exe.
- Push/release: SSH credentials were rejected in the sandbox
  (`Permission denied (publickey)`), but HTTPS push worked via stored
  credentials. `main` + tag `v0.1.0` pushed; the first Release run
  failed only at the Ubuntu apt step (packages renamed on 24.04) —
  trimmed the dep list in both workflows, moved the tag, and the
  re-run published **Spectrum v0.1.0** with Windows/Linux/macOS
  binaries + SHA256SUMS. Remote `origin` now points at HTTPS.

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
