// Shared declarations for all simulation passes. Concatenated in Rust with
// each pass file (include_str! + concat!) so every pipeline module is complete.
//
// Field textures (all rgba16float 3D):
//   velocity: xyz = velocity (world units/s), w = |curl(vel)| stored by
//             sources each substep for the next forces pass (vorticity)
//   scalars:  x = smoke density, y = fuel, z = temperature, w unused
// Bind-group contract (single layout for every sim pipeline):
//   0 uniform SimU | 1 velIn | 2 scalIn | 3 pressIn | 4 divIn | 5 noise
//   6 clamp sampler | 7 velOut | 8 scalOut | 9 pressOut | 10 divOut | 11 repeat sampler
// Ping-pong: Out textures are always the *other* slot from the matching In
// texture, so one bind group per (velIn,scalIn,pressIn) index triple covers
// every pass/direction.

struct SimU {
    // dt(s), sim time(s), cell size(world), domain size(world)
    gridDt: vec4<f32>,
    // nx, ny, nz, pressure iterations (unused in most passes)
    gridDim: vec4<u32>,
    // buoyancy, drag(1/s), turbulence strength, turbulence scale
    buoyDrag: vec4<f32>,
    // turbulence speed, wind.x, wind.y, wind.z
    turbWind: vec4<f32>,
    // smoke dissipation, fuel dissipation, temp cooling, vorticity
    decay: vec4<f32>,
    // burn rate, heat release, smoke yield, padding
    burn: vec4<f32>,
    // 4 emitters x 4 vec4 rows: [pos.xyz, radius] [fuel, smoke, temp, rate] [swirl, enabled, shape code, height] [pathVel.xyz, inherit]
    emitters: array<vec4<f32>, 16>,
    // 8 force objects x 3 vec4 rows (issue #9):
    //   [pos.xyz, radius] [strength, kind code, enabled, axial_half_len] [axis.xyz (normalized), spare]
    // kind: 0 = point (strength>0 repel, <0 attract), 1 = vortex about axis,
    //       2 = line duct along axis (axial_half_len = segment half-length).
    forces: array<vec4<f32>, 24>,
    // 4 colliders x 3 vec4 rows (issue #10):
    //   [pos.xyz, shape code] [sphere radius | box size.x, box size.y, box size.z, enabled]
    //   [plane normal.xyz (normalized), friction]
    // shape: 0 = sphere, 1 = box, 2 = plane (half-space, solid opposite normal).
    colliders: array<vec4<f32>, 12>,
    // Per-collider subtractive flags (issue #33), trailing append:
    // [subtract_smoke, subtract_flame, spare, spare] per collider.
    collider_flags: array<vec4<f32>, 4>,
    // 2 explosions x 3 vec4 rows (issue #35), trailing append:
    //   [pos.xyz, radius] [strength, enabled, age_s, envelope]
    //   [fuel, smoke, temp, front_radius]
    // Age/envelope/front are computed host-side per substep.
    explosions: array<vec4<f32>, 6>,
    // Per-face domain boundary modes (issue #10), trailing append:
    //   [x-, x+, y-, y+] [z-, z+, 0, 0]; codes 0=wall, 1=open, 2=reflect.
    domain_bc: array<vec4<f32>, 2>,
}

@group(0) @binding(0) var<uniform> u: SimU;
@group(0) @binding(1) var velIn: texture_3d<f32>;
@group(0) @binding(2) var scalIn: texture_3d<f32>;
@group(0) @binding(3) var pressIn: texture_3d<f32>;
@group(0) @binding(4) var divIn: texture_3d<f32>;
@group(0) @binding(5) var noiseTex: texture_3d<f32>;
@group(0) @binding(6) var clampSamp: sampler;
@group(0) @binding(7) var velOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(8) var scalOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(9) var pressOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(10) var divOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(11) var repeatSamp: sampler;

fn cell() -> f32 { return u.gridDt.z; }
fn domain() -> f32 { return u.gridDt.w; }
fn dt() -> f32 { return u.gridDt.x; }
fn simTime() -> f32 { return u.gridDt.y; }
fn grid() -> vec3<u32> { return u.gridDim.xyz; }

fn worldCenter(id: vec3<u32>) -> vec3<f32> {
    return (vec3<f32>(id) + vec3<f32>(0.5)) * cell();
}

fn clampId(id: vec3<i32>) -> vec3<i32> {
    return clamp(id, vec3<i32>(0), vec3<i32>(grid()) - vec3<i32>(1));
}

fn loadVel(id: vec3<u32>) -> vec4<f32> {
    return textureLoad(velIn, id, 0);
}
fn loadVelC(id: vec3<i32>) -> vec4<f32> {
    return textureLoad(velIn, clampId(id), 0);
}
fn loadScalC(id: vec3<i32>) -> vec4<f32> {
    return textureLoad(scalIn, clampId(id), 0);
}
fn loadPressC(id: vec3<i32>) -> vec4<f32> {
    return textureLoad(pressIn, clampId(id), 0);
}

fn sampleVel(worldPos: vec3<f32>) -> vec4<f32> {
    return textureSampleLevel(velIn, clampSamp, worldPos / domain(), 0.0);
}
fn sampleScal(worldPos: vec3<f32>) -> vec4<f32> {
    return textureSampleLevel(scalIn, clampSamp, worldPos / domain(), 0.0);
}

fn inGrid(id: vec3<u32>) -> bool {
    return all(id < grid());
}
