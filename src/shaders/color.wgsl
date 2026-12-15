// Colored smoke tint field (issue #25 phase 1).
//
// A dedicated ping-pong rgba16float texture pair stores a normalised
// per-emitter smoke tint (xyz multiplier on the global smoke colour;
// empty cells are white [1,1,1]). `advectColor` backtraces it with the
// same semi-Lagrangian step as the scalars; `emitColor` blends it
// towards each emitter's tint in proportion to the smoke that emitter
// injected this substep. Burn-produced smoke (advectScalars) inherits
// the local advected tint, which is correct: its fuel came from those
// emitters. The tint is normalised, so dissipation/decay of density do
// not fade the hue (a per-component dissipation belongs to a future
// multi-fuel phase 2).
//
// Own bind-group layout (deliberately not sim_common.wgsl) so the
// stock sim shaders stay bit-identical; dispatched only when
// `Params::colored_smoke` is on. The passes only *read* velIn/scalIn
// and write colOut, so the fluid trajectory is provably untouched.
//
// Bindings: 0 uniform | 1 velIn | 2 scalIn | 3 colIn |
//           4 clamp sampler | 5 colOut

struct ColorU {
    // dt(s), sim time(s), cell size(world), domain size(world)
    gridDt: vec4<f32>,
    // nx, ny, nz, spare
    gridDim: vec4<u32>,
    // 4 emitters x 2 rows: [pos.xyz, radius] [smoke*rate*2.2*dt, enabled, shape code, height]
    emitters: array<vec4<f32>, 8>,
    // Per-emitter tint rgb (w unused).
    colors: array<vec4<f32>, 4>,
}

@group(0) @binding(0) var<uniform> u: ColorU;
@group(0) @binding(1) var velIn: texture_3d<f32>;
@group(0) @binding(2) var scalIn: texture_3d<f32>;
@group(0) @binding(3) var colIn: texture_3d<f32>;
@group(0) @binding(4) var clampSamp: sampler;
@group(0) @binding(5) var colOut: texture_storage_3d<rgba16float, write>;

fn cell() -> f32 { return u.gridDt.z; }
fn domain() -> f32 { return u.gridDt.w; }
fn dt() -> f32 { return u.gridDt.x; }
fn grid() -> vec3<u32> { return u.gridDim.xyz; }

fn worldCenter(id: vec3<u32>) -> vec3<f32> {
    return (vec3<f32>(id) + vec3<f32>(0.5)) * cell();
}

fn inGrid(id: vec3<u32>) -> bool {
    return all(id < grid());
}

// advectColor: backtrace the tint with the centre velocity, exactly
// like advectScalars (advect.wgsl) but without burn/decay coupling.
@compute @workgroup_size(16, 4, 4)
fn advectColor(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let velC = textureLoad(velIn, gid, 0).xyz;
    let back = wp - velC * dt();
    let c = textureSampleLevel(colIn, clampSamp, back / domain(), 0.0);
    textureStore(colOut, gid, vec4<f32>(clamp(c.xyz, vec3<f32>(0.0), vec3<f32>(2.0)), 0.0));
}

// emitColor: blend the advected tint towards each emitter's tint by
// `inj / smoke_after` (the fraction of the post-injection smoke this
// emitter added this substep; mirrors sources.wgsl exactly, including
// the shape falloff, so tint lands where the smoke lands).
@compute @workgroup_size(16, 4, 4)
fn emitColor(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let h = cell();
    var tint = textureLoad(colIn, gid, 0).xyz;
    let smokeAfter = textureLoad(scalIn, gid, 0).x;

    for (var i = 0; i < 4; i++) {
        let base = i * 2;
        let ePos = u.emitters[base].xyz;
        let radius = max(u.emitters[base].w, 0.001);
        let injCoef = u.emitters[base + 1].x; // smoke*rate*2.2*dt
        let enabled = u.emitters[base + 1].y;
        let shape = u.emitters[base + 1].z;
        let eHeight = max(u.emitters[base + 1].w, 0.001);
        if (enabled < 0.5 || injCoef <= 0.0) { continue; }

        let rel = wp - ePos;
        var d: f32;
        if (shape < 0.5) {
            let radii = vec3<f32>(radius, max(radius * 0.45, h * 1.5), radius);
            d = length(rel / radii);
        } else if (shape < 1.5) {
            d = length(rel) / radius;
        } else if (shape < 2.5) {
            let q = abs(rel) / vec3<f32>(radius, max(eHeight * 0.5, h * 1.5), radius);
            d = max(q.x, max(q.y, q.z));
        } else if (shape < 3.5) {
            let q = vec2<f32>(
                length(rel.xz) / radius,
                abs(rel.y) / max(eHeight * 0.5, h * 1.5),
            );
            d = max(q.x, q.y);
        } else {
            let seg = max(eHeight * 0.5 - radius, 0.0);
            let cy = clamp(rel.y, -seg, seg);
            let pa = vec3<f32>(rel.x, rel.y - cy, rel.z);
            d = length(pa) / radius;
        }
        if (d > 1.2) { continue; }
        let fall = smoothstep(1.0, 0.25, d);
        let inj = injCoef * fall;
        let w = clamp(inj / max(smokeAfter, 1e-4), 0.0, 1.0);
        tint = mix(tint, u.colors[i].xyz, w);
    }
    textureStore(colOut, gid, vec4<f32>(clamp(tint, vec3<f32>(0.0), vec3<f32>(2.0)), 0.0));
}

// clearColor: white (no tint) into every texel.
@compute @workgroup_size(16, 4, 4)
fn clearColor(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    textureStore(colOut, gid, vec4<f32>(1.0, 1.0, 1.0, 0.0));
}
