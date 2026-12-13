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
    // 4 emitters x 4 vec4 rows: [pos.xyz, radius] [fuel, smoke, temp, rate] [swirl, enabled, shape code, height] [spare]
    emitters: array<vec4<f32>, 16>,
    // 8 force objects x 3 vec4 rows (issue #9):
    //   [pos.xyz, radius] [strength, kind code, enabled, axial_half_len] [axis.xyz (normalized), spare]
    // kind: 0 = point (strength>0 repel, <0 attract), 1 = vortex about axis.
    forces: array<vec4<f32>, 24>,
    // 4 colliders x 3 vec4 rows (issue #10):
    //   [pos.xyz, shape code] [sphere radius | box size.x, box size.y, box size.z, enabled]
    //   [plane normal.xyz (normalized), friction]
    // shape: 0 = sphere, 1 = box, 2 = plane (half-space, solid opposite normal).
    colliders: array<vec4<f32>, 12>,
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

// ---- analytic colliders (issue #10) ----
// Cell-centred Eulerian field: there are no positions to correct, so
// enforcement is velocity-only plus a scalar kill inside solids.
// Disabled rows are all-zero and skipped BEFORE any arithmetic; with
// no colliders configured applyColliders is the identity (bit-exact).

fn colliderSdf(base: u32, wp: vec3<f32>) -> f32 {
    let pos = u.colliders[base].xyz;
    let shape = u.colliders[base].w;
    let rel = wp - pos;
    if (shape < 0.5) {
        return length(rel) - u.colliders[base + 1u].x;
    }
    if (shape < 1.5) {
        let q = abs(rel) - u.colliders[base + 1u].xyz * 0.5;
        return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0);
    }
    return dot(rel, u.colliders[base + 2u].xyz);
}

fn colliderGrad(base: u32, wp: vec3<f32>) -> vec3<f32> {
    let pos = u.colliders[base].xyz;
    let shape = u.colliders[base].w;
    if (shape < 0.5) {
        let rel = wp - pos;
        return rel / max(length(rel), 1e-4);
    }
    if (shape < 1.5) {
        let half = u.colliders[base + 1u].xyz * 0.5;
        let d = wp - clamp(wp, pos - half, pos + half);
        let len = length(d);
        if (len > 1e-4) { return d / len; }
        // On the surface (or its face-plane extensions): dominant axis.
        let rel = wp - pos;
        let a = abs(rel) / max(half, vec3<f32>(1e-4));
        if (a.x >= a.y && a.x >= a.z) {
            return vec3<f32>(select(1.0, -1.0, rel.x < 0.0), 0.0, 0.0);
        }
        if (a.y >= a.z) {
            return vec3<f32>(0.0, select(1.0, -1.0, rel.y < 0.0), 0.0);
        }
        return vec3<f32>(0.0, 0.0, select(1.0, -1.0, rel.z < 0.0));
    }
    return u.colliders[base + 2u].xyz;
}

fn applyColliders(wp: vec3<f32>, vel0: vec3<f32>) -> vec3<f32> {
    var vel = vel0;
    let band = cell() * 2.0;
    for (var i = 0u; i < 4u; i++) {
        let b = i * 3u;
        if (u.colliders[b + 1u].w < 0.5) { continue; }
        let d = colliderSdf(b, wp);
        if (d < 0.0) { return vec3<f32>(0.0); }
        if (d >= band) { continue; }
        let n = colliderGrad(b, wp);
        let vn = dot(vel, n);
        if (vn < 0.0) { vel -= n * vn; }
        let k = 1.0 - smoothstep(0.0, band, d);
        let vt = vel - n * dot(vel, n);
        vel -= vt * (u.colliders[b + 2u].w * k);
    }
    return vel;
}

fn insideCollider(wp: vec3<f32>) -> bool {
    for (var i = 0u; i < 4u; i++) {
        let b = i * 3u;
        if (u.colliders[b + 1u].w < 0.5) { continue; }
        if (colliderSdf(b, wp) < 0.0) { return true; }
    }
    return false;
}
