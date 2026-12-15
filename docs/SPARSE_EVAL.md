# Sparse simulation evaluation (issue #24, phase 0 spike)

Status: **decision recorded (D-006)** — stay dense for now; revisit
triggers below. No engine code changes in this spike.

## Why (EmberGen reference)

EmberGen 2.0's headline is a sparse tiled solver: a virtual 8192³
space with memory only for active tiles (~10–15× more voxels than
dense). Spectrum is dense-only: fields are allocated `res³` always
(`Engine::alloc_grid`), grid clamped to 32–256³ in `Params::clamp`.

## Measured dense costs (current engine, rgba16float fields)

7 field textures (vel×2, scalars×2, pressure×2, divergence) at
8 B/texel, + 128³ RGBA8 noise (8 MiB):

| res | fields | + noise |
|---|---|---|
| 64³ | 14 MiB | 22 MiB |
| 128³ | 112 MiB | 120 MiB |
| 256³ | 896 MiB | 904 MiB |

Ping-pong doubles the advected fields (already in the ×2 above).
Optional extras now: seamless-loop snapshot (+3 tex), colored-smoke
tint pair (+2 tex, only when enabled), loop tint (+1).

Step cost is dominated by the pressure Jacobi solve:
`pressure_iters × res³` texel visits per substep (6 iters default),
plus ~10 full-grid passes per substep. At 128³ the solver is at the
edge of interactive on mid-range GPUs (see DEVELOPMENT_LOG perf
notes); 256³ is a batch/offline resolution today.

## Options compared

### (a) Tiled block-list compute (active tiles, 16³ blocks)

Tile table (buffer) + neighbour lookup in every pass; all 14+
passes (forces, projection, advection ×2, colliders, sources,
explosions, color, boundary variants) would need tile-aware
rewrites, including the pressure solve (global — tiles couple
through the Poisson equation, so a block-list Jacobi needs halo
exchange and converges differently). Memory win is real for large
mostly-empty domains, but: determinism vs the dense path becomes
backend/order-dependent, every gated feature multiplies, and the
byte-identical-preset guarantee (a core project invariant) is lost
for sparse runs. Estimated multi-week, highest risk.

### (b) NanoVDB-style read-only renderer over a dense sim

Sparsify only the raymarcher's sampling (dense sim → sparse tree
for rendering). Saves render bandwidth at large res, but the sim —
the actual VRAM/step bottleneck at 192³+ — stays dense. Does not
lift the resolution ceiling; adds a format conversion per frame
(or per export). Low value alone.

### (c) Stay dense, optimize formats (chosen)

Keep the proven dense solver; pursue measured format wins only:

- Pressure/divergence are single-channel fields stored as
  rgba16float (4× waste): an `R16Float` variant would save
  ~2×16 MiB at 128³ — but every pass binding them changes, and
  WGSL storage-texture format rules (write-only vs read-write)
  force layout surgery across the sim. Defer until profiling says
  VRAM (not step time) is the binding constraint.
- The pressure Jacobi (6–28 iters × res³) is the step-time
  bottleneck; red-black Gauss-Seidel or fewer iters + temporal
  warm-start tuning beats sparsity for step time at fixed res.
  This is a tuning project, not an architecture change.

## Decision (D-006, 2026-12-15)

Stay dense. Revisit (a) only when **both** triggers fire:
demonstrated user need for >128³ interactive domains **or** a
proven sparse prototype matching dense field stats on a 512³
virtual plume. Until then, effort goes to step-time tuning and
the feature pass set. (b) may piggyback later if a renderer-side
prototype shows >2× export-speed win at 192³+.

Acceptance for #24 phase 0 met by this doc + D-006: decision entry
merged before any engine changes; dense path remains default and
byte-identical.
