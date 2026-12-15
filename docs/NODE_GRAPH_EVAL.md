# Node-graph authoring evaluation (issue #14, phase 0 spike)

Status: **schema designed (D-007)** — implementation gated on this
spike being accepted; no graph code yet.

## Constraint recap (ROADMAP)

A graph is permitted only if nodes compile **to** the proven
`Params` model (D-005: `Params` JSON is the source of truth for
GUI, CLI, presets, tests). The graph must never become a second
source of truth that the sim reads directly.

## Proposed schema (sidecar on the Preset file, outside `params`)

`Preset` already carries `{name, description, tags, category,
params}`. Add an optional sibling key — panels and headless ignore
it entirely when absent:

```jsonc
{
  "name": "My Effect",
  "params": { /* ... unchanged ... */ },
  "graph": {
    "version": 1,
    "nodes": [
      { "id": "emit0", "kind": "emitter",  "ref": 0, "pos": [40, 60],  "enabled": true },
      { "id": "emit1", "kind": "emitter",  "ref": 1, "pos": [40, 160], "enabled": true },
      { "id": "col0",  "kind": "collider", "ref": 0, "pos": [320, 60], "enabled": true },
      { "id": "boom0", "kind": "explosion","ref": 0, "pos": [180, 260], "enabled": true }
    ],
    "edges": [ ["emit0", "col0"] ]   // organizational only (layout/flow hints)
  }
}
```

- `kind` ∈ emitter | force | collider | light | explosion;
  `ref` = index into the matching `Params` list.
- `enabled` mirrors the referenced object's own `enabled` flag
  (kept in sync by the graph UI; the Params flag stays authoritative
  for the sim). Canvas position is pure view state.
- Edges carry **no simulation semantics** in the MVP — they document
  author intent and drive layout/grouping only. This is deliberate:
  sim features that would need real graph semantics (per-node
  routing/merging of fields) do not exist in the solver.

## Compilation rule

Graph ⇄ Params is an identity projection: graph edits mutate the
referenced `Params` list entries (add/remove/reorder/enable), and
Params list edits reflect into the graph view by `ref`. There is no
separate graph evaluator. Headless/CLI load `params` exactly as
today; a preset with a graph renders **pixel-identical** to the
same preset with the graph stripped (assertable by test: dump
preset → strip graph → headless hash equal).

## MVP UI (phase 1, after spike acceptance)

Canvas (egui) listing nodes by kind with drag positioning,
enable toggle, duplicate/remove wired to the existing lists, and
click-to-select scrolling the relevant inspector section. No new
sim features, no new Params fields. Panels keep working on
graph-less presets (graph section hidden/disabled with an
"Initialize graph from scene" action that stamps nodes from the
current lists).

## Risks / non-goals

- Panel clutter is a demonstrated owner sensitivity (v0.11.2
  revert): the graph canvas must be opt-in (docked panel toggled
  from the Transport bar), never default-visible.
- No procedural/randomized graph generation, no shader graph —
  authoring layer only (ROADMAP constraint).
- Index/`ref` drift when lists reorder via panels: mitigated by
  stable node `id`s and re-deriving `ref` on load (drop nodes
  whose ref is out of range, with a status note).

Acceptance for #14 phase 0 met by this doc + D-007: design reviewed
in-tree before any UI code.
