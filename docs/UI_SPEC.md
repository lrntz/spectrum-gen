# Spectrum — UI / UX & Preset Specification

Status: v1 MVP spec for implementation. Stack: Rust + `egui` (immediate mode) + `wgpu`.
Scope: interactive flame/smoke editor + PNG snapshot/sequence export. Headless CLI
(`spectrum --preset <file.json> --frames N --fps F --out <dir>`) loads the same preset
JSON (§3) with no UI. Timeline authoring (keyframe tracks, emitter
paths, repeat/seamless looping) shipped in v0.11.0; no node graph or
mesh import in v1.

Conventions: world units = metres, Y-up, domain = fixed 4 m cube centred on origin
(floor at `y = -2`). All JSON field names are `snake_case`. UI defaults in §2 are the
built-in "Campfire" values. Every slider shows a tooltip with its one-line meaning.

---

## 1. Layout

```
+----------------------------------------------------------------------------------------------------+
| SPECTRUM  flame & smoke            Preset: Campfire [v]        [Save preset] [Export v]  [?]   |
+--------------+-------------------------------+---------------------------+-------------------------+
| PRESETS      |                               | INSPECTOR               |                         |
|  > Campfire  |      CENTRAL VIEWPORT         | v Simulation            |                         |
|    Bunsen... |                               | v Fire                  |                         |
|    Torch     |   .-- hint pill (top-centre) -+ > Smoke                 |                         |
|    Bonfire   |   | drag: orbit  wheel: zoom || > Render                |                         |
|    Chimney.. |   | shift+drag: pan          || > Emitters (1)     [+]  |                         |
|    Volcano.. |   `--------------------------' | > Export                |                         |
|    Blue Gas..|                               |                         |                         |
|  [Load...]   |                               |                         |                         |
|  [Save as..] |                               |                         |                         |
| TRANSPORT    |                               |                         |                         |
| [>] [|>] [R] |                               |                         |                         |
| Play  Step Reset                              |                         |                         |
| Time scale   |                               |                         |                         |
| [----o----] 1.0x                             |                         |                         |
| [Quality v][Grid][Bounds]  <- floating, bottom-left of viewport     |                         |
+--------------+-------------------------------------------------------+-------------------------+
| FPS graph 60 | sim 4.2 ms  render 6.1 ms | 64^3 | 1920x1080 @1.0x | <GPU name> | AUTO - HIGH * |
+----------------------------------------------------------------------------------------------------+
```

### 1.1 Top bar (`TopBottomPanel::top`, ~40 px)

Left: wordmark `SPECTRUM` (accent-coloured `S`), muted subtitle `flame & smoke`, version.
Centre: current-preset `ComboBox` (same state as the left library list, §1.2; selecting
either applies the preset per §4). Right: **Save preset**, **Export** split-button
(menu: PNG snapshot / PNG sequence …), **?** button opening a shortcuts dialog (§4.3).
No transport controls here — they live in the left panel.

### 1.2 Left panel (`SidePanel::left`, default 220 px, resizable 180–300 px)

- **Presets library**: vertical list of built-in preset buttons (28 px rows), selected row
  = accent left-bar + lighter background + `>` marker. `[Load...]` opens JSON load (§4.4);
  `[Save as...]` opens JSON save. User presets loaded from file appear at the list bottom
  under a `User` subheading and are removable via right-click `Remove` (session only in v1).
- **Transport**: three buttons in a row — Play/Pause toggle (label + icon, wider than the
  others), **Step** (advance exactly one sim frame while paused), **Reset** (clear fields,
  sim time → 0). Below: `Time scale` slider 0.05–3.0 (log-ish feel via default range only).
- **Simulation readout** (small, muted, monospace): `t = 12.40 s · steps 744 · grid 64³`.

### 1.3 Central viewport (`CentralPanel`)

wgpu canvas filling the panel. Rendered via an egui-wgpu paint callback (preferred) or a
blitted `TextureId`; overlays are egui widgets laid over the same rect.

- **Hint pill** (top-centre, translucent dark, 11 px muted text):
  `drag: orbit · wheel: zoom · shift+drag: pan` — persists, dismissible with `x`
  (stored in app state, not persisted in v1). If no emitters exist it reads
  `No emitters — add one in the inspector →`.
- **Floating mini-controls** (bottom-left, pill background): `Frame (F)` button,
  toggles `Floor grid` and `Bounds box`, quality `ComboBox` (Low/Medium/High/Ultra/Custom).
  These mirror the Render inspector fields (single source of truth, §2.4).
- Camera: orbit around target (default `(0,-0.3,0)`), distance 1–12 m (default 5.5 m),
  wheel zoom, Shift+drag pan, F = frame domain/emitters. Touch/pinch: out of scope v1.

### 1.4 Right inspector (`SidePanel::right`, default 320 px, resizable 260–420 px)

Sections are `CollapsingHeader`s (§2), state persisted only for the session. Order:
Simulation, Fire, Smoke, Render, Emitters, Export. Simulation + Fire expanded by default.

### 1.5 Bottom status bar (`TopBottomPanel::bottom`, 28 px)

Left→right, all 11 px monospace: **FPS graph** (last 120 frames, 90×18 px painter
sparkline, accent line, green when ≥50 % of target), `60 fps · sim 4.2 ms · render 6.1 ms`,
`grid 64³`, viewport res `1920×1080 @1.0×`, GPU adapter name (from wgpu `AdapterInfo.name`,
truncated), **adaptive-quality badge** (`AUTO · HIGH · 160 steps`, accent dot; click cycles
Auto → Low → Medium → High → Ultra and sets `auto_quality` accordingly).

---

## 2. Parameters

All values are live: editing a slider mutates app state and the new value reaches the GPU
uniforms on the next frame (no Apply button). `Range` is the slider clamp. DragValues are
used for XYZ vectors and precise numbers alongside sliders where space allows.

### 2.1 Simulation (`simulation`)

| JSON field | Range | Default | Unit | Meaning |
|---|---|---|---|---|
| `grid_resolution` | 48 / 64 / 96 / 128 | 64 | cells³ | Cubic grid resolution; change reallocates (§4.2). |
| `substeps` | 1–8 | 2 | steps/frame | Solver substeps per displayed frame (stability). |
| `time_scale` | 0.05–3.0 | 1.0 | × | Simulation speed multiplier (transport slider). |
| `buoyancy` | 0–3 | 1.0 | gain | Upward accel from temperature/density. |
| `vorticity` | 0–3 | 0.8 | 1/s | Vorticity confinement (keeps small swirls alive). |
| `drag` | 0–0.30 | 0.05 | 1/s | Velocity damping per second. |
| `wind` | [-5,5] per axis | `[0,0,0]` | m/s | Constant wind vector (XYZ sliders). |
| `turbulence_strength` | 0–5 | 1.2 | gain | Curl-noise force amplitude. |
| `turbulence_scale` | 0.1–3.0 | 0.8 | m | Curl-noise wavelength (smaller = finer detail). |
| `turbulence_speed` | 0–3 | 1.0 | × | Curl-noise animation speed. |

Fixed in v1 (not exposed): base `dt = 1/60 s` scaled by `time_scale / substeps`, domain 4 m.

### 2.2 Fire (`fire`, plus top-level `palette`)

| JSON field | Range | Default | Unit | Meaning |
|---|---|---|---|---|
| `palette` | enum (see §3.1) | `inferno` | — | Colour ramp for flame emission. |
| `fuel_emission_scale` | 0–3 | 1.0 | × | Global multiplier on per-emitter `fuel_amount`. |
| `temperature_gain` | 0–5 | 2.0 | gain | How much burning fuel heats the temperature field. |
| `cooling_rate` | 0–2 | 0.35 | 1/s | Temperature decay toward ambient. |
| `flame_intensity` | 0–4 | 1.6 | HDR × | Flame emission brightness before exposure. |
| `blackbody_bias_k` | −2000–2000 | 0 | K | Shifts temperature before the blackbody ramp. |
| `fuel_consumption` | 0–3 | 1.0 | 1/s | Rate at which fuel burns away into heat. |

### 2.3 Smoke (`smoke`)

| JSON field | Range | Default | Unit | Meaning |
|---|---|---|---|---|
| `density_scale` | 0–3 | 1.0 | × | Renderer density multiplier (look, not sim). |
| `dissipation` | 0–0.50 | 0.08 | 1/s | Smoke density decay over time. |
| `color` | hex `#RRGGBB` | `#9AA3AD` | sRGB | Base smoke albedo colour. |
| `ambient_light` | 0–2 | 0.35 | gain | Flat ambient term lighting the smoke. |
| `flame_lighting` | 0–3 | 1.0 | gain | How strongly nearby flame lights the smoke. |
| `absorption` | 0.1–5.0 | 1.2 | 1/m | Raymarch extinction coefficient for smoke. |

### 2.4 Render (`render`)

| JSON field | Range | Default | Unit | Meaning |
|---|---|---|---|---|
| `quality` | Low/Medium/High/Ultra/Custom | High | — | Preset bundle for steps + scale (below). |
| `raymarch_steps` | 32–256 | 160 | steps | Volume raymarch steps; manual edit ⇒ `Custom`. |
| `resolution_scale` | 0.25–1.0 | 1.0 | × | Viewport render-target scale vs. window size. |
| `exposure` | 0.1–4.0 | 1.2 | × | Final HDR exposure gain. |
| `background_color` | hex `#RRGGBB` | `#0D1117` | sRGB | Background colour (gradient bottom). |
| `background_mode` | Solid / Gradient | Gradient | — | Solid colour or vertical gradient. |
| `floor_grid` | bool | on | — | Draw floor grid plane at `y = -2`. |
| `bounds_box` | bool | on | — | Draw domain cube wireframe. |
| `show_emitters` | bool | on | — | Draw emitter gizmo discs in viewport. |
| `auto_quality` | bool | on | — | Adapt steps/scale to hold `target_fps`. |
| `target_fps` | 30–120 | 60 | fps | Target for adaptive quality. |

Quality bundles: Low = 64 steps @0.5×, Medium = 96 @0.75×, High = 160 @1.0×, Ultra = 256 @1.0×.

### 2.5 Emitters (`emitters[]` — editable list)

UI: one collapsible card per emitter (header = name + enable checkbox), **[+ Add emitter]**,
per-card Duplicate / Remove buttons. Emitter gizmos (disc outline at position/radius) are
drawn when `render.show_emitters` is on; gizmos are display-only in v1.

| JSON field | Range | Default | Unit | Meaning |
|---|---|---|---|---|
| `name` | string | `Emitter 1` | — | Label shown in card header. |
| `enabled` | bool | on | — | Injects particles/fields when true. |
| `shape` | Disc / Sphere | Disc | — | Emission area shape (disc faces up). |
| `position` | [-2,2] per axis | `[0,-1.75,0]` | m | Emitter centre (XYZ sliders). |
| `radius` | 0.02–1.00 | 0.25 | m | Emission disc/ball radius. |
| `rate` | 0–5 | 1.0 | × | Injection rate multiplier. |
| `swirl` | 0–5 | 0.5 | gain | Tangential swirl velocity at emission. |
| `initial_velocity` | [-5,5] per axis | `[0,0.3,0]` | m/s | Injection velocity vector (jets!). |
| `fuel_amount` | 0–3 | 1.0 | × | Fuel field injected per tick. |
| `smoke_amount` | 0–3 | 0.8 | × | Smoke density injected per tick. |
| `temperature_amount` | 0–3 | 1.0 | × | Temperature injected per tick. |

---

## 3. Presets

### 3.0 JSON shape (field names per §2; `snake_case` everywhere)

```json
{
  "name": "Campfire", "version": 1, "palette": "inferno",
  "simulation": { "grid_resolution": 64, "substeps": 2, "time_scale": 1.0, "buoyancy": 1.0 },
  "fire":       { "fuel_emission_scale": 1.0, "flame_intensity": 1.6 },
  "smoke":      { "density_scale": 1.0, "color": "#9AA3AD" },
  "render":     { "quality": "high", "raymarch_steps": 160, "exposure": 1.2 },
  "emitters":   [ { "name": "Logs", "enabled": true, "shape": "disc", "position": [0,-1.75,0], "radius": 0.45 } ]
}
```

Omitted fields fall back to the §2 defaults on load (forward-compatible). Unknown fields ignored.
`quality` in JSON is lowercase: `low | medium | high | ultra | custom`.

### 3.1 Palettes (`fire.palette` ComboBox)

| Value | Look |
|---|---|
| `inferno` | Classic orange→yellow→white fire (default). |
| `ember` | Deep red-orange, long smouldering flames, less white. |
| `blue_gas` | Pale blue core, near-transparent outer cone (gas flames). |
| `lava` | Dark-red→orange→yellow, heavy and hot (volcano/forge). |
| `toxic` | Acid green→yellow, experimental (gas leaks, stylised FX). |

### 3.2 Built-in presets

Values not shown = §2 defaults. Each preset must read as a different scene within 1 s of playback.

**Campfire** — broad, lazy orange flames, moderate grey smoke. The reference look.

```json
{ "name": "Campfire", "palette": "inferno",
  "simulation": { "grid_resolution": 64, "substeps": 2, "time_scale": 1.0, "buoyancy": 1.0, "vorticity": 0.9, "drag": 0.05, "wind": [0.1, 0.0, 0.05], "turbulence_strength": 1.2, "turbulence_scale": 0.8, "turbulence_speed": 1.0 },
  "fire": { "fuel_emission_scale": 1.0, "temperature_gain": 2.0, "cooling_rate": 0.35, "flame_intensity": 1.6, "blackbody_bias_k": 0, "fuel_consumption": 1.0 },
  "smoke": { "density_scale": 1.0, "dissipation": 0.08, "color": "#9AA3AD", "ambient_light": 0.35, "flame_lighting": 1.0, "absorption": 1.2 },
  "render": { "quality": "high", "raymarch_steps": 160, "exposure": 1.2, "resolution_scale": 1.0, "auto_quality": true },
  "emitters": [ { "name": "Logs", "enabled": true, "shape": "disc", "position": [0, -1.75, 0], "radius": 0.45, "rate": 1.0, "swirl": 0.4, "initial_velocity": [0, 0.3, 0], "fuel_amount": 1.0, "smoke_amount": 0.8, "temperature_amount": 1.0 } ] }
```

**Bunsen Burner** — thin, quiet blue cone; almost no smoke, almost no turbulence.

```json
{ "name": "Bunsen Burner", "palette": "blue_gas",
  "simulation": { "grid_resolution": 64, "substeps": 2, "time_scale": 1.0, "buoyancy": 1.6, "vorticity": 0.3, "drag": 0.02, "wind": [0, 0, 0], "turbulence_strength": 0.25, "turbulence_scale": 0.3, "turbulence_speed": 0.5 },
  "fire": { "fuel_emission_scale": 1.2, "temperature_gain": 3.0, "cooling_rate": 0.6, "flame_intensity": 1.2, "blackbody_bias_k": -500, "fuel_consumption": 1.4 },
  "smoke": { "density_scale": 0.15, "dissipation": 0.30, "color": "#9AA3AD", "ambient_light": 0.35, "flame_lighting": 0.2, "absorption": 0.6 },
  "render": { "quality": "high", "raymarch_steps": 128, "exposure": 1.1, "resolution_scale": 1.0, "auto_quality": true },
  "emitters": [ { "name": "Burner jet", "enabled": true, "shape": "disc", "position": [0, -1.85, 0], "radius": 0.07, "rate": 0.7, "swirl": 0.05, "initial_velocity": [0, 1.8, 0], "fuel_amount": 1.2, "smoke_amount": 0.05, "temperature_amount": 1.4 } ] }
```

**Torch** — raised, spinning teardrop of ember-orange flame with a wisp of smoke.

```json
{ "name": "Torch", "palette": "ember",
  "simulation": { "grid_resolution": 64, "substeps": 3, "time_scale": 1.0, "buoyancy": 1.8, "vorticity": 1.4, "drag": 0.03, "wind": [0.3, 0.0, 0.0], "turbulence_strength": 0.9, "turbulence_scale": 0.35, "turbulence_speed": 1.2 },
  "fire": { "fuel_emission_scale": 1.4, "temperature_gain": 2.4, "cooling_rate": 0.25, "flame_intensity": 2.0, "blackbody_bias_k": -300, "fuel_consumption": 0.9 },
  "smoke": { "density_scale": 0.5, "dissipation": 0.12, "color": "#8A8F98", "ambient_light": 0.3, "flame_lighting": 1.4, "absorption": 1.5 },
  "render": { "quality": "high", "raymarch_steps": 160, "exposure": 1.3, "resolution_scale": 1.0, "auto_quality": true },
  "emitters": [ { "name": "Torch head", "enabled": true, "shape": "sphere", "position": [0, -1.2, 0], "radius": 0.09, "rate": 1.2, "swirl": 1.2, "initial_velocity": [0, 2.5, 0], "fuel_amount": 1.4, "smoke_amount": 0.3, "temperature_amount": 1.2 } ] }
```

**Bonfire** — big, bright, windy, churning; denser smoke, higher grid.

```json
{ "name": "Bonfire", "palette": "inferno",
  "simulation": { "grid_resolution": 96, "substeps": 2, "time_scale": 1.0, "buoyancy": 1.3, "vorticity": 1.2, "drag": 0.08, "wind": [0.6, 0.0, 0.2], "turbulence_strength": 2.2, "turbulence_scale": 1.2, "turbulence_speed": 1.3 },
  "fire": { "fuel_emission_scale": 2.2, "temperature_gain": 2.8, "cooling_rate": 0.30, "flame_intensity": 2.4, "blackbody_bias_k": 0, "fuel_consumption": 1.2 },
  "smoke": { "density_scale": 1.6, "dissipation": 0.05, "color": "#A7ADB8", "ambient_light": 0.4, "flame_lighting": 1.2, "absorption": 1.8 },
  "render": { "quality": "ultra", "raymarch_steps": 192, "exposure": 1.2, "resolution_scale": 1.0, "auto_quality": true },
  "emitters": [ { "name": "Pyre", "enabled": true, "shape": "disc", "position": [0, -1.7, 0], "radius": 0.85, "rate": 2.0, "swirl": 0.7, "initial_velocity": [0, 0.5, 0], "fuel_amount": 2.0, "smoke_amount": 1.2, "temperature_amount": 1.8 } ] }
```

**Chimney Smoke** — effectively flameless: a pale grey plume bending in the wind.

```json
{ "name": "Chimney Smoke", "palette": "inferno",
  "simulation": { "grid_resolution": 64, "substeps": 2, "time_scale": 1.0, "buoyancy": 0.7, "vorticity": 0.6, "drag": 0.04, "wind": [1.2, 0.0, 0.4], "turbulence_strength": 0.7, "turbulence_scale": 0.6, "turbulence_speed": 0.8 },
  "fire": { "fuel_emission_scale": 0.2, "temperature_gain": 0.6, "cooling_rate": 0.8, "flame_intensity": 0.3, "blackbody_bias_k": 0, "fuel_consumption": 2.0 },
  "smoke": { "density_scale": 1.4, "dissipation": 0.03, "color": "#B8BDC4", "ambient_light": 0.6, "flame_lighting": 0.2, "absorption": 0.9 },
  "render": { "quality": "high", "raymarch_steps": 160, "exposure": 1.1, "resolution_scale": 1.0, "auto_quality": true },
  "emitters": [ { "name": "Chimney pot", "enabled": true, "shape": "disc", "position": [0, -1.4, 0], "radius": 0.18, "rate": 1.0, "swirl": 0.15, "initial_velocity": [0, 1.0, 0], "fuel_amount": 0.1, "smoke_amount": 2.0, "temperature_amount": 0.15 } ] }
```

**Volcano Vent** — violent dark ash column, lava palette, heavy turbulence.

```json
{ "name": "Volcano Vent", "palette": "lava",
  "simulation": { "grid_resolution": 96, "substeps": 3, "time_scale": 1.0, "buoyancy": 2.2, "vorticity": 1.6, "drag": 0.06, "wind": [0.4, 0.0, -0.2], "turbulence_strength": 2.8, "turbulence_scale": 1.5, "turbulence_speed": 1.6 },
  "fire": { "fuel_emission_scale": 1.2, "temperature_gain": 3.0, "cooling_rate": 0.20, "flame_intensity": 2.8, "blackbody_bias_k": 300, "fuel_consumption": 0.8 },
  "smoke": { "density_scale": 2.2, "dissipation": 0.02, "color": "#3A3632", "ambient_light": 0.18, "flame_lighting": 0.8, "absorption": 2.0 },
  "render": { "quality": "ultra", "raymarch_steps": 224, "exposure": 1.3, "resolution_scale": 1.0, "auto_quality": true },
  "emitters": [ { "name": "Vent", "enabled": true, "shape": "disc", "position": [0, -1.6, 0], "radius": 0.7, "rate": 2.5, "swirl": 2.0, "initial_velocity": [0, 3.0, 0], "fuel_amount": 1.2, "smoke_amount": 2.0, "temperature_amount": 2.0 } ] }
```

**Blue Gas Flare** — raised industrial flare bent sideways by wind; blue, mostly smokeless.

```json
{ "name": "Blue Gas Flare", "palette": "blue_gas",
  "simulation": { "grid_resolution": 64, "substeps": 3, "time_scale": 1.0, "buoyancy": 2.0, "vorticity": 0.8, "drag": 0.02, "wind": [1.5, 0.0, -0.3], "turbulence_strength": 1.8, "turbulence_scale": 0.5, "turbulence_speed": 2.0 },
  "fire": { "fuel_emission_scale": 2.5, "temperature_gain": 3.0, "cooling_rate": 0.4, "flame_intensity": 2.2, "blackbody_bias_k": -800, "fuel_consumption": 1.6 },
  "smoke": { "density_scale": 0.35, "dissipation": 0.15, "color": "#6B7280", "ambient_light": 0.3, "flame_lighting": 0.6, "absorption": 0.8 },
  "render": { "quality": "high", "raymarch_steps": 160, "exposure": 1.2, "resolution_scale": 1.0, "auto_quality": true },
  "emitters": [ { "name": "Flare stack tip", "enabled": true, "shape": "disc", "position": [0, -0.9, 0], "radius": 0.22, "rate": 1.8, "swirl": 0.3, "initial_velocity": [0, 3.5, 0], "fuel_amount": 2.5, "smoke_amount": 0.25, "temperature_amount": 1.6 } ] }
```

---

## 4. Interaction details

### 4.1 Applying values

- **Preset switch = instant reset** (v1: no dirty-confirm dialog). Selecting a preset loads
  all fields, clears sim fields, zeroes sim time, and resumes playback state unchanged.
  Unsaved slider edits are discarded silently — the preset name in the top bar is the
  source of truth. (A `*` dirty marker next to the preset name is a v2 nicety.)
- **Sliders/draggers/colours immediate-apply**: mutation happens in the same egui frame;
  uniforms are re-uploaded before the next GPU frame. No Apply/OK buttons anywhere.
- **Grid resolution change** (`grid_resolution` ComboBox): sets `needs_realloc`. On the
  next frame the sim textures (density/fuel/temperature/velocity) are recreated at the new
  size and the sim is reset; a status-bar toast `Grid 96³ — simulation reset` confirms.
  Viewport shows the new sim from the second frame (1 blank frame is acceptable).
- Quality changes are instant (steps/scale are uniforms/render-target size only).
  `auto_quality` may then override steps/scale continuously; the status badge always shows
  the *effective* values.

### 4.2 Transport & camera

Play/Pause toggles `playing`. Step (`Step` button) advances one sim frame
(`dt × time_scale`, honouring substeps) and stays paused. Reset clears fields + time but
keeps camera and all parameters. Panel-embedded hint: while paused, Step button pulses the
accent colour. Auto-quality responds within ~0.5 s of a sustained FPS drop.

### 4.3 Keyboard shortcuts

Active when the viewport/panels have focus and not while typing in a text field
(guard: `!ctx.wants_keyboard_input()`).

| Key | Action |
|---|---|
| `Space` | Play / pause |
| `R` | Reset simulation |
| `F` | Frame camera on domain + emitters |
| `1` `2` `3` `4` | Quality Low / Medium / High / Ultra (turns `auto_quality` off) |
| `S` | PNG snapshot of viewport to `spectrum_YYYYMMDD_HHMMSS.png` |
| `Esc` | Cancel running sequence export / close dialog |

Modifier note: `S`/`R`/`F` are plain keys (no Ctrl) by design for a viewport-first app;
they are inert in text inputs. The `?` dialog lists these shortcuts.

### 4.4 Export panel (right inspector, bottom section)

- **PNG snapshot**: button + `S` shortcut. Reads back the current render target (at
  `resolution_scale`), flips Y, writes PNG (`image` crate). Toast: `Saved <path>`.
- **PNG sequence**: fields `frames` (1–600, default 120), `fps` (12–60, default 24),
  output folder (text + Browse, `rfd` folder dialog, default `./frames`). Start runs the
  sim headlessly-stepped offscreen without disturbing playback (save/restore sim state is
  NOT required in v1 — sequence export resets the sim, then restores `playing` state).
  Progress bar + frame counter in the panel; `Esc`/Cancel aborts, keeping written frames.
  Files: `frame_0001.png … frame_NNNN.png` (image-sequence convention for compositing).
- **Preset JSON**: `Save preset…` (file dialog, `.json`, serialises current §2 state) and
  `Load preset…` (parse + validate; on error show a red toast with the serde error and
  keep the current scene untouched). Built-ins are read-only; saving over one via the file
  dialog simply writes that path — the built-in list itself never changes.

### 4.5 Empty & error states

- **No GPU / adapter error** (wgpu `request_adapter` fails or no `compatible surface`):
  viewport shows a centred card: `No compatible GPU found` + guidance (update drivers,
  enable hardware acceleration, check `WGPU_ADAPTER` env) + `Retry` button (re-run adapter
  init). All inspector controls disabled (`ui.add_enabled(false, …)`); preset browsing and
  JSON save/load still work. Status bar shows `GPU: none`. CLI equivalent: stderr message, exit code 2.
- **No emitters**: amber inline banner in Emitters section (`No emitters — the scene will
  stay empty`) with [+ Add emitter] button; hint pill text changes (§1.3). Sim still runs.
- **All emitters disabled**: same banner variant (`All emitters disabled`).
- **Preset load error / bad JSON**: toast + status-bar error text for 5 s; scene unchanged.
- **Sequence folder unwritable**: red toast `Cannot write to <folder>`; export does not start.

Toasts: small bottom-centre stack over the viewport, auto-expire 4 s (errors 6 s), max 3.

---

## 5. Visual design tokens

Dark, near-black blue-grey theme; one accent. Base spacing unit 8 px (half-step 4 px).

| Token | Value | Use |
|---|---|---|
| `bg_app` | `#0B0E13` | Window background |
| `panel` | `#12161D` | Side/top/bottom panels |
| `panel_alt` | `#1A202A` | Headers, cards, selected rows |
| `border` | `#262E3A` | 1 px panel/card borders, separators |
| `accent` | `#FF7A29` | Ember orange: play, sliders' fill, selection, links |
| `accent_hover` | `#FF8F4D` | Hover state of accent widgets |
| `accent_active` | `#E85D10` | Pressed state |
| `text` | `#E6E9EF` | Primary labels/values |
| `muted` | `#8A93A3` | Secondary labels, hints |
| `faint` | `#5C6575` | Disabled text, placeholders |
| `success` / `warn` / `error` | `#4ADE80` / `#FACC15` / `#F87171` | Badges, banners, toasts |
| `viewport_bg` | gradient `#05070A` → `#0D1117` | Default scene background |

Shape & spacing: panel padding 12 px, section gaps 8 px, control gaps 4–6 px, card radius
6 px, button/slider radius 4 px, hint-pill radius 999 (fully rounded). Window shadow on,
1 px borders everywhere (no double borders: panel edge *or* card edge, not both).

Type: egui default font stack (no custom font in v1). Body 13 px, small/muted 11 px,
section headers 13 px semibold-ish (accent tick `▸`/`▾` from `CollapsingHeader`), stats and
numeric readouts monospace 11 px. Letter-spacing is unavailable in egui — wordmark uses
plain caps text.

egui `Style` mapping (adapt names to the pinned egui version — `Rounding` vs
`CornerRadius`): set `visuals.panel_fill`, `window_fill`, `extreme_bg_color = #0B0E13`,
`selection.bg_color = accent`, `hyperlink_color = accent`, widget corners 4 px, window
corners 6 px, `spacing.item_spacing = (8, 6)`, `spacing.button_padding = (10, 4)`,
`spacing.window_margin = 12`. Dark-mode only in v1 (no light theme toggle).

### 5.1 Slider guidance (egui)

- Use `egui::Slider` with `show_value(true)`; value label right-aligned, monospace,
  min width ~64 px so digits don't jitter. Log feel for `time_scale` is faked by range only.
- Accent fill comes from `selection.bg_color`; handle inherits widget colours — do not
  custom-paint sliders in v1. Disabled sliders render at `faint` via `add_enabled(false)`.
- Every label gets `on_hover_text(meaning)` (the §2 "Meaning" column, verbatim).
- Vector params (`wind`, `position`, `initial_velocity`): three compact `DragValue`s
  labelled X/Y/Z (speed 0.01, clamp to range) — one row per vector, no sliders, to save space.
- Colours (`smoke.color`, `background_color`): swatch button opening `color_picker`;
  JSON stores `#RRGGBB` (alpha ignored in v1).
- ComboBoxes (`grid_resolution`, `palette`, `quality`, `shape`): `ComboBox::from_id_source`
  with width filling the row; grid-res ComboBox triggers §4.1 realloc-on-select.

---

## 6. Implementation notes for the egui layer

- Single `App` state struct mirroring §2 (`simulation`, `fire`, `smoke`, `render`,
  `emitters: Vec<Emitter>`, `palette`, `playing`, `sim_time`, `current_preset: String`,
  `needs_realloc: bool`, `toasts`, `fps_history: VecDeque<f32>`). Presets are `Preset`
  structs (serde `Serialize/Deserialize`) embedded via `include_str!`/`const` JSON — the
  same struct the CLI loads.
- Frame loop: panels mutate state → if `needs_realloc`, recreate sim passes → step sim
  (if playing or Step pressed) → upload uniforms → render viewport callback → draw status bar.
- Adaptive quality: every 30 frames, if `auto_quality`, compare avg FPS vs `target_fps` ±10 %;
  step steps/scale up or down one notch (clamped 32–256 steps, 0.25–1.0 scale); badge text
  updates. Never exceeds the user-selected quality on the way up.
- Viewport overlays use `Area`/layered `ui.put()` over the central rect, sized after the
  callback rect is known; they must not consume drag events meant for the camera
  (hint pill `Sense::hover` only). Mini-controls use normal button sense.
- File dialogs via `rfd` (only when a button/keypress requests one — never block the loop).
- Acceptance check: launch → Campfire flames within 1 s; switch through all 7 presets and
  confirm each §3.2 look is distinguishable; `S` writes a PNG; sequence of 24 frames @24 fps
  writes 24 files; force fake adapter failure → §4.5 card appears.
