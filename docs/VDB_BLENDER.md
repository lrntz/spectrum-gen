# Blender 4.5 / 5.0 — what happens to a dropped/imported multi-grid `.vdb`, and why flames are grey by default

Investigation for Spectrum (`exports/test-volumetric4.vdb`: float grids
`density` = smoke+flame density, `smoke`, `fuel`, `temperature` in
Kelvin 0…2400, fuel-gated). Builds tested, headless:

- Blender **4.5.4 LTS** (`b3efe983cc58`, 2025-10-28), OpenVDB `12, 0, 0`
- Blender **5.0.0** (`a37564c4df7a`, 2025-11-18), OpenVDB `12, 0, 0`

All experiments: `blender.exe --background --factory-startup --python <script>`.
Scripts and logs are under `exports/` only (see Appendix). Background in
`docs/OPENVDB.md` §9 was re-checked against these builds where it matters.

**Provenance key:** **[P]** = proven by an experiment in this session
(command + numbers quoted). **[I]** = inferred from those experiments,
from the dumped defaults, or from `docs/OPENVDB.md` source reading.
Version differences are called out explicitly; “both” means 4.5.4 and
5.0.0 behaved identically in the cited test.

---

## 0. Headline answers

1. **Drag-and-drop = `bpy.ops.object.volume_import` in both versions.**
   `VIEW3D_FH_vdb_volume.bl_import_operator = "OBJECT_OT_volume_import"`
   in `…/scripts/startup/bl_operators/view3d.py:296-304`, byte-identical
   in 4.5 and 5.0 **[P]**.
2. **That operator creates a Volume object with _no material at all_**
   (`material_slots == []`, `data.materials == []`, `active_material is None`,
   both versions) **[P]**. There is no “default imported material node
   tree” to dump — the tree does not exist.
3. **Cycles and Eevee then render a material-less volume exactly as if a
   fresh Principled Volume node with factory defaults had been assigned**
   — pixel-identical (all 230 400 RGBA channels equal) in 4.5 Cycles
   _and_ 4.5 Eevee **[P]**. That fallback is the whole story:
   `Density Attribute="density"` (grey smoke works), but
   `Color Attribute=""`, `Blackbody Intensity=0`, `Emission Strength=0`
   — so colour/temperature/flame grids cannot show as fire by default.
4. **No `.vdb` grid name/type/value tested can change that** **[P]**:
   files containing float `density`+`temperature`+`flame`, and
   `density`+vec3 `color`+`temperature`, all render neutral grey
   (warm-pixel fraction 0.0000) with no material / default PV.
5. **Vec3 float grids are written as `Tree_vec3s_5_4_3`** (not
   `vec3f`) by OpenVDB 12 — byte-proven in files written by Blender’s
   bundled `openvdb` Python module **[P]**. Value payload is exactly
   3× float (12 B vs 4 B per value); masks/tags are unchanged.
6. **Two scaling traps matter for any manual recipe** **[P]**:
   PV’s *Temperature Attribute* socket multiplies the attribute by
   1000 (grid value `2.0` ≡ constant Temperature `2000 K`), while
   Volume Info / Attribute-node temperature outputs are raw.
   Spectrum’s Kelvin values (0…2400) therefore become 0…2.4 MK on the
   PV-attribute path — blown-out white/blue, not orange.
   And in **5.0 Cycles only**, vec3 `color` grids sample as black
   through every node route tested (Eevee 5.0 and all of 4.5 work) **[P]**.

---

## 1. The import operator (drag-drop equivalent)

- `bpy.ops.object.volume_import` exists in both: RNA type
  `OBJECT_OT_volume_import`, properties include `filepath`, `directory`,
  `files`, `filter_volume=True`, `align`, `location`, `rotation`, `scale`
  **[P]** (dumped via `get_rna_type()`).
- No other VDB import operator exists in either build: enumerating all
  `bpy.ops.*` containing “vol”/“vdb” yields only `object.volume_add`,
  `object.volume_import`, `world.convert_volume_to_mesh` **[P]**.
- Drag-drop file handler, both installs
  (`scripts/startup/bl_operators/view3d.py:296-304`, identical text):

  ```python
  class VIEW3D_FH_vdb_volume(FileHandler):
      bl_idname = "VIEW3D_FH_vdb_volume"
      bl_label = "OpenVDB volume"
      bl_import_operator = "OBJECT_OT_volume_import"
      bl_file_extensions = ".vdb"
  ```

- The test file, when imported, lands at
  `location=(0,0,0) rotation=(0°,0°,0°) scale=(1,1,1)` in both **[P]**.
  Its creator metadata is `spectrum-gen/0.3.0` (byte scan, §5), i.e. not
  the `"Houdini…"` prefix of `docs/OPENVDB.md` §9, so no heuristic
  +90° X rotation fires **[P for this file; I for the general rule]**.
  Its baked transform is visible in `matrix_object` below.

## 2. What the imported object actually contains

Dumped immediately after `volume_import` on `test-volumetric4.vdb`,
after removing factory objects (`exports/probe_focus.py`,
`exports/probe_grids.py`; identical in 4.5 and 5.0 unless noted):

```
VERSION 4.5.4 LTS openvdb True 12,  0,  0          (5.0: VERSION 5.0.0, same OpenVDB)
IMPORT {'FINISHED'}
VOLUME_OBJECTS [('test-volumetric4', 'test-volumetric4')]
OBJ test-volumetric4 loc=(0,0,0) rot_deg=(0,0,0) scale=(1,1,1)
  material_slots=[] active_material=None
  data.materials=[]
  data.filepath='…\exports\test-volumetric4.vdb' is_sequence=False
  frames start=1 dur=0 offset=0
  velocity_grid='' vx='' vy='' vz=''
  ALL MATERIALS: ['Dots Stroke', 'Material']        <- factory-scene leftovers only
```

`data.materials == []` and `obj.material_slots == []` in **both**
versions **[P]**. The only materials in `bpy.data.materials` are the
factory-startup defaults (`Material` = the deleted Cube’s
Principled-BSDF surface material, `Dots Stroke` = Grease Pencil);
neither is assigned to the volume. **So the requested “created object’s
material node tree” listing is: there is none.** (For completeness, the
factory `Material` tree is the usual 2-node surface tree,
`Principled BSDF → Material Output.Surface`, Volume input unlinked —
it belongs to the deleted Cube, not to the import.)

### 2.1 Volume grids: only visible on the _evaluated_ object

The original (unevaluated) `Volume` datablock reports **zero** grids —
a lazy-loading artefact, same in both versions **[P]**:

```
data.grids type=<class 'bpy_prop_collection'> len=0 list=[]
obj.attributes  -> AttributeError("'Object' object has no attribute 'attributes'")
data.attributes -> AttributeError("'Volume' object has no attribute 'attributes'")
```

After a depsgraph evaluation the grids appear. Working APIs (both
versions) **[P]**:

```python
dg = bpy.context.evaluated_depsgraph_get()
ev = obj.evaluated_get(dg)
len(ev.data.grids)                 # 4
gs = ev.evaluated_geometry()       # <GeometrySet: 4 volume grids>  (no args in 4.5/5.0)
gs.volume                          # bpy.types.Volume
[g.name for g in gs.volume.grids]  # same 4 grids
```

Notes: `Object.evaluated_geometry()` takes **no** positional argument
in 4.5/5.0 (`TypeError` if given the depsgraph) **[P]**; `GeometrySet`
public dir is
`['curves','grease_pencil','instances_pointcloud','mesh','mesh_base','name','pointcloud','volume']`
(+ `from_evaluated_object`) **[P]**. `Object`/`Volume` have no
`.attributes` in Python (unlike `Mesh.data.attributes`) — for volumes,
the grids _are_ the attributes, exposed only via `Volume.grids` **[P]**.

Evaluated grid listing for `test-volumetric4.vdb` (4.5 = 5.0) **[P]**:

```
GRID 'density'     data_type=FLOAT channels=1 is_loaded=False
GRID 'fuel'        data_type=FLOAT channels=1 is_loaded=False
GRID 'smoke'       data_type=FLOAT channels=1 is_loaded=False
GRID 'temperature' data_type=FLOAT channels=1 is_loaded=False
  (all four) matrix_object =
    ((0.125,0,0,-4), (0,0,-0.125,4), (0,0.125,0,-4), (0,0,0,1))
```

`VolumeGrid` RNA properties are only
`name, data_type, channels, matrix_object, is_loaded`
(+ methods `load()/unload()`) **[P]**. The matrix shows the file’s
baked Y-up→Z-up rotation (index Y→world Z, index Z→world −Y) with
voxel size 0.125 over 64³ voxels **[P]**.

Other Volume RNA state at import (both) **[P]**: `velocity_grid=''`,
`velocity_x/y/z_grid=''`, `velocity_unit='FRAME'`, `velocity_scale=1.0`;
`display.density=1.0`, `display.interpolation_method='LINEAR'`,
`display.wireframe_type='BOXES'`; `render.precision='HALF'`,
`render.space='OBJECT'`, `render.step_size=0.0`, `render.clipping≈0.001`.
So nothing is pre-wired for velocity either.

Independent cross-check of file contents with Blender’s bundled
OpenVDB Python (§5): all four grids `Tree_float_5_4_3`, bbox
`(0,0,0)..(63,63,63)`, 262 144 active voxels each; ranges:
density 0…8.81, fuel 0…2.54, smoke 0…3.51, **temperature 0…2400** **[P]**.

## 3. The “default material”: a fresh Principled Volume’s defaults

Since import creates no material, the relevant question becomes what
a user gets by adding the obvious node. A freshly created
`ShaderNodeVolumePrincipled` (both versions, identical) **[P]**:

```
PV IN[0]  'Color'               NodeSocketColor            (0.5, 0.5, 0.5, 1.0)  links=0
PV IN[1]  'Color Attribute'     NodeSocketString           ''                      links=0
PV IN[2]  'Density'             NodeSocketFloat            1.0                     links=0
PV IN[3]  'Density Attribute'   NodeSocketString           'density'               links=0
PV IN[4]  'Anisotropy'          NodeSocketFloatFactor      0.0
PV IN[5]  'Absorption Color'    NodeSocketColor            (0,0,0,1)
PV IN[6]  'Emission Strength'   NodeSocketFloat            0.0
PV IN[7]  'Emission Color'      NodeSocketColor            (1,1,1,1)
PV IN[8]  'Blackbody Intensity' NodeSocketFloatFactor      0.0
PV IN[9]  'Blackbody Tint'      NodeSocketColor            (1,1,1,1)
PV IN[10] 'Temperature'         NodeSocketFloatColorTemperature 1000.0
PV IN[11] 'Temperature Attribute' NodeSocketString         'temperature'           links=0
PV IN[12] 'Weight'              NodeSocketFloat            0.0
PV OUT[0] 'Volume'
```

And the renderer fallback for a material-less volume **is** this node:
rendering the vec3 test file (§4) with no material vs with a fresh PV
gave **pixel-identical PNGs in 4.5 Cycles and in 4.5 Eevee**
(`MAXDIFF 0.0, NEQUAL 230400/230400` channels, `exports/compare_pngs.py`)
**[P]**, and identical pixel statistics in 5.0 Cycles/Eevee **[P]**.
In other words: drag-drop → no material → renderer silently uses
exactly the defaults above. (That this fallback exists in the
renderers rather than the operator is **[I]** from the pixel identity;
the pixel identity itself is **[P]**.)

Volume Info node outputs (both): `Color, Density, Flame, Temperature`
(no inputs) **[P]**. Attribute node outputs: `Color, Vector, Fac, Alpha`
in 4.5 — renamed `Factor` in 5.0 **[P]** (a real 4.5→5.0 API difference).

## 4. What the default does with each grid — render experiments

Method (`exports/render_probe.py`, 320×180, Cycles 16 samples +
denoising, sun + dark world, centre-pixel statistics; “warm” =
`R > G+0.08 and R > B+0.08`). Test files were built for this
investigation (Appendix): a constant 32³ file with float `density=2`,
vec3 `color=(1.0,0.2,0.0)`, float `temperature` (Kelvin values), and
variants isolating each effect.

### 4.1 `density` (float, named `"density"`) — wired, grey smoke **[P]**

`Density Attribute='density'` is pre-filled even in a fresh PV, and
the no-material fallback inherits it. The original Spectrum file
renders as grey smoke by default (4.5 Cycles: overall mean
`(0.247,0.253,0.293)`, centre `(0.340,0.344,0.369)`, warm fraction
0.0000) — density shapes the cloud, colour does not appear.
`smoke`/`fuel` grids are referenced by _no_ default socket
**[P]** (defaults table above) and have no visible effect by default
**[I]**.

### 4.2 `temperature` (float, named `"temperature"`) — name wired, effect switched off **[P]**

`Temperature Attribute='temperature'` is pre-filled, so a PV node
_reads_ a grid of that name — but `Blackbody Intensity=0.0` (and
`Emission Strength=0.0`) means it emits nothing by default. Raising
Blackbody Intensity proves the grid is being read (original file,
4.5 Cycles: intensity 1 → overall `(0.445,0.450,0.484)`, centre
≈`(0.996,0.996,0.997)` clipped white, vs default centre
`(0.340,0.344,0.369)`).

**Scaling trap (important [P]):** the PV *Temperature Attribute*
path multiplies attribute values by **1000**. Controlled tests
(volume density 0.3, constant temperature, Cycles):

| Setup | Centre RGB | Warm frac |
|---|---|---|
| no material / PV default | (0.399, 0.401, 0.412) | 0.00 |
| const. Temperature=2000 K, BB=1 (attribute cleared) | (0.912, 0.715, 0.595) | 1.00 |
| **grid `temperature`=2.0, BB=1 (attribute path)** | **(0.910, 0.711, 0.592)** | **1.00** |
| grid `temperature`=1.0, BB=1 (attribute path) | (0.635, 0.416, 0.409) | 1.00 |
| const. Temperature=1000 K, BB=1 | (0.639, 0.416, 0.409) | 1.00 |
| grid `temperature`=2000 (Kelvin), BB=1e-7 … 1 | (0.9997…) clipped white | 0.00 |
| grid `temperature`=2000, BB=1e-13 | (0.494, 0.515, 0.560) — blue-dominant delta | 0.00 |

So attribute `1.0 ≡ 1000 K`, `2.0 ≡ 2000 K` (matching within render
noise, 4.5 and 5.0 Cycles identically: 5.0 gave `(0.911,0.713,0.594)`
for the `2.0` case; 4.5 Eevee `(0.892,0.703,0.596)`) **[P]**.
Spectrum’s Kelvin-stored temperatures (0…2400) thus become
0…2 400 000 K effective on this path — saturated white/blue, never
orange. The *constant* Temperature socket, by contrast, is a sane
Kelvin input (2000 K/BB=1 → orange above; BB=0.01 barely registers;
6500 K/BB=0.01 → neutral white), and at BB=1e-12 it has no visible
effect at all — i.e. the ×1000 behaviour is specific to the
attribute path **[P]**.

Volume Info and Attribute-node temperature outputs are **raw**
(no ×1000) **[P]**: feeding grid value `2.0` through either into
`PV.Temperature` (attribute cleared, BB=1) rendered identical to
default (temperature interpreted as 2 K → no emission). Recipes
must pick one convention and be consistent (§6).

### 4.3 `color` (vec3, named `"color"`) — _not_ wired by default **[P]**

`Color Attribute=''` in a fresh PV. With a vec3 `color` grid present
in the file, no-material and fresh-PV renders are neutral grey
(4.5 Cycles centre `(0.378,0.379,0.382)`, warm 0.00) — the grid is
imported and listed (§2 APIs show `color VECTOR_FLOAT channels=3`)
but ignored. Setting `Color Attribute='color'` manually turns the
same file orange-red in 4.5 Cycles (centre `(0.342,0.145,0.0003)`,
warm 1.00) and 4.5 Eevee `(0.502,0.227,0.0003)` **[P]**. Volume Info
`Color` and Attribute-node `Color` outputs behave the same when
linked manually 4.5 (centre `(0.496,0.225,0.0003)`) **[P]** — i.e.
Volume Info _does_ hardcode the name `"color"`, but nothing wires
Volume Info up by default, and there is no default material to wire it.

**5.0 Cycles anomaly [P]:** in Blender 5.0.0 Cycles, vec3 `color`
sampling returns black through _all three_ manual routes
(PV `Color Attribute`, Volume Info `Color`, Attribute node `Color`):
centre `(0.0003,0.0003,0.0003)`, warm 0.00 — verified with two
independent writers (bundled-pyOpenVDB blosc file and my
uncompressed file), with `vector_type` invariant _and_ covariant,
and with `Volume.render.precision='FULL'`. Controls: PV
`Color Attribute='no_such_grid_xyz'` falls back to grey (identical
to no-material), proving a missing grid is _not_ the cause — the
`color` grid is found but sampled as (0,0,0) in 5.0 Cycles.
5.0 **Eevee** renders it orange correctly (centre
`(0.498,0.225,0.0003)`, VI route `(0.675,0.328,0.0004)`) **[P]**.
Cause is **[I]**: a NanoVDB vec3-conversion problem in 5.0.0 Cycles
— consistent with the vec3-_double_ variant (§5) failing outright
there with `ERROR Error converting OpenVDB to NanoVDB grid:
GridHandle was constructed with an invalid host buffer` and a
process crash (exit −1073740791) **[P]**.

### 4.4 `flame` (float, named `"flame"`) — not wired by default; Volume Info reads it **[P]**

A file with `density`+`temperature`+`flame=1.5` renders grey with no
material / default PV (identical statistics to the flame-less file).
Manually wiring Volume Info `Flame → PV.Emission Strength` (with
Emission Color set orange by hand in the test) glows warm in both
Cycles versions: centre `(0.973,0.874,0.796)` in 4.5 and
`(0.972,0.873,0.795)` in 5.0, warm 1.00 **[P]**. So Volume Info’s
`Flame` output hardcodes the grid name `"flame"` — again, only on
the manual route. (On the original Spectrum file, which has no
`flame` grid, the same wiring does nothing visible **[P]**.)

### 4.5 Summary of default wiring

| Grid (name, type) | Default PV/fallback use | Proven |
|---|---|---|
| `density`, FLOAT | **Used**: `Density Attribute='density'`, × Density input 1.0 → grey scattering | [P] |
| `temperature`, FLOAT | Name pre-filled (`Temperature Attribute='temperature'`) but **inert**: `Blackbody Intensity=0`, `Emission Strength=0`. If enabled: attribute ×1000 | [P] |
| `color`, vec3s→VECTOR_FLOAT | **Ignored**: `Color Attribute=''` | [P] |
| `flame`, FLOAT | **Ignored** by PV/fallback; only Volume Info `Flame` reads it (manual wiring) | [P] |
| `smoke`, `fuel`, FLOAT | Ignored by default (no socket references them) | [I] from defaults dump |
| `velocity`, vec3s | Ignored: `velocity_grid=''` at import | [P] |

## 5. Vec3 grids: creating them, the exact type string, buffer layout

### 5.1 Creating a vec3 volume grid in Blender (internal) **[P]**

Geometry Nodes: `Store Named Attribute` has **no VOLUME domain** in
either version (setting `domain='VOLUME'` → enum error listing
`POINT, EDGE, FACE, CORNER, CURVE, INSTANCE, LAYER`). The grid-era
node works: `GeometryNodeStoreNamedGrid` with
`data_type='VECTOR_FLOAT'` turns its `Grid` socket into
`NodeSocketVector`; storing `(1.0,0.2,0.0)` under name `"color"` on a
Volume Cube yields evaluated grids `density FLOAT/1ch` +
`color VECTOR_FLOAT/3ch` in both versions **[P]**. (`FieldToGrid`
exists as a class in 5.0; in 4.5 creating it by that idname fails —
not needed here.)

### 5.2 Exporting `.vdb` from Blender: there is no operator **[P]**

Exhaustive checks in both 4.5.4 and 5.0.0 _found no VDB export_:

- All `bpy.ops.wm.*`: `alembic/collada/obj/ply/stl/usd_export`,
  imports, etc. — **no `vdb_export`** (full list dumped).
- All relevant `bpy.types`: `GeometryNodeImportVDB` exists;
  **no export-VDB node/operator type**. (5.0 adds grid nodes such as
  `FieldToGrid`, `GridPrune`, `SetGridTransform` — still no export.)
- Binary string scan of both `blender.exe` files: `vdb_export` ×0,
  `Export OpenVDB` ×0, `WM_OT_vdb` ×0 in both; `OBJECT_OT_volume_import` ×1 each.
- Script-tree grep for “vdb”: only the import file-handler (§1),
  the Geo Nodes Import VDB menu item, and fluid-cache settings.

So experiment 3’s “create in Blender → export” step cannot be done
with stock 4.5/5.0 operators. The vec3 files below were instead
written with **Blender’s own bundled OpenVDB Python module**
(`…/python/lib/site-packages/openvdb.cp311-win_amd64.pyd` +
`blender.shared/openvdb.dll`; `openvdb.LIBRARY_VERSION=(12,0,0)`,
`FILE_FORMAT_VERSION=224`) — i.e. the same OpenVDB library Blender
links — run under Blender’s bundled `python.exe`. That is a
producer-side route, **not** a Blender UI export.

### 5.3 Exact grid-type string: `Tree_vec3s_5_4_3` **[P]**

`openvdb.Vec3SGrid` (C++ `Vec3fGrid`, `Vec3<float>`):
`valueTypeName()='vec3s'`, `info()` → `Type: Tree_vec3s_5_4_3`,
`nodeLog2Dims=[0,5,4,3]`. Byte scans of produced files:

| File | Size | Type strings found (byte offsets) |
|---|---|---|
| pyOpenVDB vec3-only (blosc) | 9 964 | `Tree_vec3s_5_4_3` @78 |
| pyOpenVDB multi (density+color+temp, blosc) | 45 329 | `Tree_float_5_4_3` @80, `Tree_vec3s_5_4_3` @9925, `Tree_float_5_4_3` @19830 |
| my uncompressed float-only 32³ | 296 720 | `Tree_float_5_4_3` @122 |
| my uncompressed vec3-only 32³ | 853 780 | `Tree_vec3s_5_4_3` @120 |
| my uncompressed multi 32³ | 1 447 014 | float @122, vec3s @296733, float @1150412 |
| Spectrum `test-volumetric4.vdb` | 5 087 746 | `Tree_float_5_4_3` ×4 (@123, 1272031, 2543936, 3815847) |

**The string is `vec3s`, not `vec3f`.** An exporter emitting
`Tree_vec3f_5_4_3` has not been tested **[I: expect reader rejection
as an unregistered grid type]** — use `Tree_vec3s_5_4_3`.
(The distinct `Vec3DGrid` writes `Tree_vec3d_5_4_3` /
Blender `VECTOR_DOUBLE`; it imports and lists fine, but crashes
5.0 Cycles per §4.3 — do not emit vec3d colour grids **[P]**.)

### 5.4 Buffer layout: identical structure, 3× value bytes **[P]**

Tree shape is the standard 5-4-3 for both (`Tree_float_5_4_3` /
`Tree_vec3s_5_4_3`). Everything except the _value size_ is
byte-identical in structure (per `docs/OPENVDB.md` §6–8, verified by
round-tripping my uncompressed writer through an independent
reader — `openvdb.readAll` returned exact names/types/min-max and
sampled voxel values, and Blender imported it in both versions):

| Component (32³ dense example) | FLOAT | vec3s |
|---|---|---|
| root background | 4 B (f32) | 12 B (3×f32) |
| upper child+value masks (32768 slots) | 4096+4096 B | same |
| upper tag byte | 1 B (`6`) | same |
| upper tile values (32768) | 131 072 B | 393 216 B |
| lower masks (4096 slots) | 512+512 B | same |
| lower tag + tile values (4096) | 1 B + 16 384 B | 1 B + 49 152 B |
| leaf value masks (64 leaves × 8×u64, topology) | 4 096 B | same |
| leaf buffers ×64 leaves: mask 64 B + tag 1 B + 512 values | 64+1+2048 = 2 113 B/leaf (135 232 B total) | 64+1+6144 = 6 209 B/leaf (397 376 B total) |
| **total value payload** (upper+lower+leaf values) | **278 528 B** | **835 584 B (×3)** |

(The payload row counts values only; leaf masks/tags are the
remaining bytes in the leaf-buffer row.) Measured complete single-grid uncompressed
files: float **296 720 B** vs vec3s **853 780 B**, difference
**557 060 B** = value-payload difference 557 056 + background 8 +
descriptor/metadata strings −4 (`color` shorter than `density`
twice, type strings equal length 16) — exact **[P]**.
Generalises **[I from the same formula]**: uncompressed value
payload = `12 B × (32768 + 4096 + leaf_voxels)` for vec3s vs
`4 B × (…)` for float; all mask/tag/metadata sizes unchanged
except root background and name/type strings. (Official-writer
files use blosc+active-mask compression — both my pyOpenVDB
single-grid files were ~9.9 KB — so on-disk ratios in practice
depend on compressibility, but the _uncompressed_ layout above is
what a Spectrum-style minimal writer must emit.)

Blender import of the vec3 files (both versions): grid listed as
`data_type=VECTOR_FLOAT channels=3` (vec3d → `VECTOR_DOUBLE`), and
still **no material is created** **[P]**.

## 6. Minimal recipe for “flames by default”

### 6.1 Proven negative: file contents alone cannot do it **[P]**

Because import creates no material and the renderer fallback is a
fresh PV (`Color Attribute=''`, `Blackbody Intensity=0`,
`Emission Strength=0`), **no grid name/type/value combination
tested makes a merely-dragged file show fire colours** in either
version, in Cycles or Eevee. Tested combinations that all rendered
neutral grey (warm fraction 0.0000, statistics identical to
density-only): the original 4-float-grid file;
density+vec3-color+temperature; density+temperature+flame;
uncompressed equivalents. There is also no material field in the
`.vdb` format to smuggle a shader in (`docs/OPENVDB.md` §3–4)
**[I]**, and the import operator fills no material slot regardless
of scene defaults in factory startup **[P; I for custom startup files]**.

Therefore “flames on drag-drop with zero user shader work” requires
something _outside_ the `.vdb`: a provided material (assigned by
the user with one click — e.g. a Spectrum `.blend`/preset), an
add-on, or manual node setup. What the exporter _can_ do is emit
grids that each proven one-node/preset route needs, with correct
names, types and value conventions:

### 6.2 Grids an exporter should emit (all import-proven in 4.5+5.0) **[P]**

| Grid name | OpenVDB type | Values | Why |
|---|---|---|---|
| `density` | `Tree_float_5_4_3` (FLOAT,1ch) | ≥0, direct scale | Only grid the default *uses* (grey smoke). Must be named exactly `density`. |
| `temperature` | FLOAT | **Kelvin ÷ 1000** (0…2.4 for 0…2400 K) **if** targeting PV Temperature Attribute; Kelvin raw only for Attribute/VI→Temperature-input recipes | PV attribute path ×1000 **[P]** (§4.2). Pick one convention and document it in Spectrum; do not mix. |
| `color` | `Tree_vec3s_5_4_3` (VECTOR_FLOAT,3ch) | linear RGB, direct (flame ramp) | PV `Color Attribute='color'` / VI `Color` **[P]** — but black in 5.0 Cycles (§4.3); works 4.5 Cycles/Eevee + 5.0 Eevee. Costs 3× uncompressed value payload. |
| `flame` | FLOAT | ≥0 emission-driving (test: constant 1.5 → bright) | VI `Flame → Emission Strength` **[P]**, works in both Cycles versions. Cheapest cross-version colour-emission grid. |
| `smoke`, `fuel` | FLOAT | as simulated | Ignored by default **[I]**; keep only for manual shaders/other DCCs. |

### 6.3 Closest user recipes (one PV material; settings proven unless noted)

**Recipe B — blackbody (only route proven warm in 4.5 Cycles, 5.0
Cycles and 4.5 Eevee [P]; 5.0 Eevee [I] same kernel behaviour):**
PV with defaults except `Blackbody Intensity ≈ 0.1…1`
(density/path-length dependent; tests: BB=1, density 0.3, temp-grid
2.0 → centre `(0.910,0.711,0.592)`; BB=0.01 → barely warm),
`Temperature Attribute='temperature'` (default), temperature grid
stored as **Kelvin/1000**. Optionally also
`Color Attribute='color'` — but that tints scattering only, and is
black in 5.0 Cycles (§4.3).

**Recipe A — colour scattering:** PV defaults +
`Color Attribute='color'`, `Blackbody Intensity=0` → orange in
4.5 Cycles/Eevee and 5.0 Eevee **[P]**; black volume in 5.0 Cycles
**[P]** — do not rely on this alone for 5.0.

**Recipe C — Volume Info (manual wiring):** `VI.Color → PV.Color`,
`VI.Flame → PV.Emission Strength` with Emission Color set to a
fire colour by hand (test used `(1.0,0.4,0.08)`) **[P]**.
Cautions **[P]**: if you link `VI.Density → PV.Density`, clear
`Density Attribute` (both set ⇒ density is multiplied twice —
observed darker render); `VI.Temperature` is raw, so with a
Kelvin/1000 grid you must ×1000 before `PV.Temperature`
(attribute cleared), or feed a Kelvin grid directly.

### 6.4 Recommendation for Spectrum

Emit `density` (float), `flame` (float, derived from
temperature/fuel), and `temperature` **rescaled to Kelvin/1000
under the same grid name** (documenting the Blender PV-attribute
convention), plus optionally `color` (vec3s) for Eevee/4.5 users.
Ship the Recipe-B PV settings as a preset material and tell users
to assign it (one action); do not promise drag-drop flames from
the `.vdb` alone — that is proven impossible in 4.5.4/5.0.0 stock
Blender. Avoid vec3d grids entirely (5.0 Cycles crash) **[P]**.

## 7. Other 4.5 → 5.0 differences encountered

- PV defaults, import operator/handler, evaluated-grid APIs,
  temperature ×1000, flame/Volume-Info behaviour: **identical** **[P]**.
- Attribute node output `Fac` → `Factor` **[P]**.
- Render engine enum `BLENDER_EEVEE_NEXT` (4.5) → `BLENDER_EEVEE` (5.0) **[P]**.
- `Material.use_nodes`/`World.use_nodes` deprecation warnings in 5.0
  (“expected to be removed in Blender 6.0”) **[P]**.
- 5.0 Cycles vec3 colour = black; vec3d colour crashes NanoVDB
  conversion **[P]** (§4.3/§5.3).
- 5.0 Geometry Nodes has more grid nodes; still no VDB export **[P]**.

## Appendix — scripts, files, reproduction

Scripts (all under `exports/`, none shipped): `probe_ops.py`,
`probe_ops2.py`, `probe_import.py`, `probe_focus.py`,
`probe_grids.py`, `probe_any.py`, `probe_geonodes_vec3.py`,
`probe_geonodes2.py`, `probe_openvdb_py.py`, `make_vec3_vdb.py`,
`make_bb_test.py`, `make_uncompressed_vdb.py`, `render_probe.py`,
`render_geonodes_color.py`, `analyze_png.py`, `compare_pngs.py`;
logs `probe_*.log`, `render_*.log`; generated test files
`test-vec3color-multi.vdb`, `test-vec3color-only.vdb`,
`test-floatonly-32.vdb`, `test-vec3color-covariant.vdb`,
`test-vec3d-color.vdb`, `test-bb-lowdens.vdb`, `test-flamegrid.vdb`,
`test-temp1.vdb`, `test-temp2.vdb`, `test-uncompressed-*.vdb`,
`renderprobe_*.png`.

Representative commands:

```powershell
& "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe" --background --factory-startup --python "exports\probe_focus.py"
& "C:\Program Files\Blender Foundation\Blender 5.0\blender.exe" --background --factory-startup --python "exports\probe_focus.py"
& "C:\Program Files\Blender Foundation\Blender 4.5\4.5\python\bin\python.exe" "exports\make_vec3_vdb.py"   # bundled pyOpenVDB
& "C:\Program Files\Blender Foundation\Blender 4.5\4.5\python\bin\python.exe" "exports\make_uncompressed_vdb.py"
& "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe" --background --factory-startup --python "exports\render_probe.py" -- "exports\test-vec3color-multi.vdb" CYCLES "none,pv_default,pv_colorattr" 7
```

Uncertainties carried forward: the _cause_ of 5.0 Cycles vec3-black
is inferred (NanoVDB conversion), not isolated in Blender source;
Eevee-5.0 blackbody with Kelvin/1000 grids is inferred from
4.5 Eevee + 5.0 Cycles; density-attribute exact scaling is assumed
direct (name/wiring proven, scale not isolated); `Tree_vec3f_…`
rejection is inferred, not tested.
