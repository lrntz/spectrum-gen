# Alembic & USD interchange — evaluation (issue #27, 2026-12-14)

Phase-0 evaluation only, per the issue's own scoping: no code lands
before this decision. Spectrum today has **no particle system**
(issue #22 is unstarted), so there is currently nothing particle-shaped
to export; the only time-varying data we could write would be per-frame
points sampled from the fields, which no DCC workflow asked for.

## Alembic (.abc, Ogawa) — DEFER

Options assessed:

- **Hand-rolled Ogawa writer (points only).** Spectrum has precedent
  for hand-rolled formats (OpenVDB in `src/vdb.rs`, EXR in
  `src/exr.rs`), but Ogawa is a different class of format: a
  hierarchical, schema-typed container (header/metadata, object
  hierarchy, time sampling, per-object schemas, buffer pooling and
  CRCs) where readers (Blender, Houdini, Maya) are strict about
  schema conformance. A points-only writer is conceivable, but the
  long tail (schema strings, sampling intervals, attribute typing,
  transforms) must match reference implementations byte-for-byte to
  open correctly everywhere — validation burden far exceeds the VDB
  and EXR writers, whose formats are flat by comparison.
- **Rust crate.** As of 2026-12 there is no mature pure-Rust Alembic
  *writer*: `ogawa-rs` is a work-in-progress *reader* (basic parsing,
  partial curves), and `alembic-sys` is a v0.0.0 placeholder around
  the native C++ library, which conflicts with D-004 (minimal deps,
  no native build steps) and cross-platform CI.

Decision: **defer**. Revisit when *both* hold:

1. Issue #22 (GPU particles) has landed — real per-frame particle
   data exists to export (positions/velocities/ids/life).
2. Either `ogawa-rs` (or a successor) grows a maintained writer, or a
   scoped spike demonstrates a hand-rolled points-only Ogawa subset
   opening in current Blender *and* Houdini with documented checks —
   the acceptance gate the issue already names.

## USD — DEFER

Options assessed:

- **Rust bindings (`rust-usd`).** Covers reading/editing assets, but
  pulls the OpenUSD C++ dependency surface (or a large binding tree)
  into a deliberately minimal-dependency binary; USD's value is scene
  composition, which Spectrum does not model (no scene graph — a
  single simulation + camera).
- **Native Rust implementations (`openusd` and peers).** Actively
  developed and promising, but young; adopting one now would stake a
  user-facing format on a moving target.

Decision: **defer**. Revisit triggers: a DCC-shot workflow actually
needs USD output from Spectrum (e.g. camera + volume references for a
sequence), *and* a Rust USD writer has a stable 1.x with CI-proven
cross-platform builds. Until then, cameras travel as JSON (issue #19)
and volumes as VDB — both already open correctly in Blender/Houdini.

## Standing rule

Per D-004, neither format gets a dependency or a writer without a
fresh spike + `DEVELOPMENT_LOG.md` justification at implementation
time. This document records the revisit triggers so the issue can
close as *evaluated and deferred* rather than staying vaguely open.
