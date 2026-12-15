// Explosions (issue #35 v2): one-shot impulse + structured doses.
//
// explosionVel (after projection/object forces, before advection —
// the post-projection slot object_forces uses, so the Jacobi solve
// does not erase it): a compact-support radial shell Δv at the
// decelerating shock front, plus a toroidal vortex-ring Δv seeded
// about +Y through the blast centre (up inside the ring, out at the
// top, down outside) — the mushroom mechanism the solver's vorticity
// confinement then preserves. All profiles are exactly zero beyond
// their support (no infinite tails).
//
// explosionScal (after the collider scalar kill, before sources, so
// solids cannot be refilled): flash-core fuel/smoke/temp dose at the
// rising core (afterburn folded in host-side), plus smoke deposited
// in the vortex-ring torus (distance to the ring circle), which the
// ring velocity then expands into a halo. (A spherical shell dose
// was tried first: deposits along the expanding front fill a ball.)
//
// The host (Params::explosion_state) integrates the configured
// totals into per-substep amounts, so the delivered impulse/doses
// are fps- and substep-count-invariant. Idle rows are all zero and
// the passes are not dispatched at all when nothing is active.
//
// Own bind-group layout (like color.wgsl) so stock sim shaders stay
// bit-identical. Bindings: 0 uniform | 1 velIn | 2 scalIn |
// 3 velOut | 4 scalOut. Out slots are always the other ping-pong.

struct ExplosionU {
    // dt(s), sim time(s), cell size(world), domain size(world)
    gridDt: vec4<f32>,
    // nx, ny, nz, spare
    gridDim: vec4<u32>,
    // 2 explosions x 4 rows:
    //  r0: [pos.xyz, front_R]
    //  r1: [core_pos.xyz, core_R]
    //  r2: [dv_shell, Gamma_step, ring_R, ring_y(=pos.y)]
    //  r3: [fuel_step, smoke_step, temp_step, ring_step]
    rows: array<vec4<f32>, 8>,
}

@group(0) @binding(0) var<uniform> u: ExplosionU;
@group(0) @binding(1) var velIn: texture_3d<f32>;
@group(0) @binding(2) var scalIn: texture_3d<f32>;
@group(0) @binding(3) var velOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(4) var scalOut: texture_storage_3d<rgba16float, write>;

fn cell() -> f32 { return u.gridDt.z; }
fn grid() -> vec3<u32> { return u.gridDim.xyz; }

fn worldCenter(id: vec3<u32>) -> vec3<f32> {
    return (vec3<f32>(id) + vec3<f32>(0.5)) * cell();
}

fn inGrid(id: vec3<u32>) -> bool {
    return all(id < grid());
}

// Chaotic asymmetry (owner pass): a perfectly radial, analytic blast
// reads fake. Cheap 3D value noise (no texture fetch) patches the
// shell/ring Δv and the core dose so the front breaks into lobes.
// Deterministic per blast index (seed offset below); varies only
// spatially, so totals are preserved on average.
fn hash31(p: vec3<i32>) -> f32 {
    let q = vec3<f32>(f32(p.x), f32(p.y), f32(p.z));
    return fract(sin(dot(q, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453123);
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * (3.0 - 2.0 * f);
    let c000 = hash31(i);
    let c100 = hash31(i + vec3<i32>(1, 0, 0));
    let c010 = hash31(i + vec3<i32>(0, 1, 0));
    let c110 = hash31(i + vec3<i32>(1, 1, 0));
    let c001 = hash31(i + vec3<i32>(0, 0, 1));
    let c101 = hash31(i + vec3<i32>(1, 0, 1));
    let c011 = hash31(i + vec3<i32>(0, 1, 1));
    let c111 = hash31(i + vec3<i32>(1, 1, 1));
    let x00 = mix(c000, c100, u.x);
    let x10 = mix(c010, c110, u.x);
    let x01 = mix(c001, c101, u.x);
    let x11 = mix(c011, c111, u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

@compute @workgroup_size(16, 4, 4)
fn explosionVel(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let h = cell();
    var vel = textureLoad(velIn, gid, 0).xyz;

    for (var i = 0; i < 2; i++) {
        let base = i * 4;
        let r0 = u.rows[base];
        let r2 = u.rows[base + 2];
        let dvShell = r2.x;
        let dvRing = r2.y;
        if (dvShell == 0.0 && dvRing == 0.0) { continue; }
        let pos = r0.xyz;
        let frontR = max(r0.w, 1e-3);
        let rel = wp - pos;
        let dist = length(rel);

        if (dvShell != 0.0 && dist > 1e-4) {
            // Compact shell: 0 at centre, 1 at the front, exactly 0
            // beyond 1.65 * frontR. Patched by value noise so the
            // front lobes instead of expanding as a perfect sphere.
            let uu = dist / frontR;
            let shellP = smoothstep(0.0, 1.0, uu) * (1.0 - smoothstep(1.0, 1.65, uu));
            let patchiness = vnoise(rel * 1.4 + vec3<f32>(f32(i) * 19.19));
            let chaos = mix(0.55, 1.45, patchiness);
            vel += (rel / dist) * shellP * dvShell * chaos;
        }

        if (dvRing != 0.0) {
            // Vortex ring by Biot-Savart summation over 48 filament
            // segments (SIMULATED ring, not a localised torus swirl):
            // the full induced field — axial jet through the ring
            // interior, entrainment below, downwash outside, and the
            // ring's own self-induced translation — emerges from
            // v = Gamma/(4pi) * sum(dl x r / |r|^3) with core
            // regularisation sigma. dvRing carries Gamma_step
            // (circulation delivered this substep; host converts the
            // peak-swirl-velocity dose via Gamma = 2*pi*sigma*v).
            // Circulation varies per segment (noise) so the ring
            // wobbles and folds instead of staying analytic.
            let ringR = max(r2.z, 1e-3);
            let sigma = max(1.8 * h, 0.22 * ringR);
            let centre = vec3<f32>(pos.x, r2.w, pos.z);
            let seg = 48.0;
            let dPhi = 6.2831853 / seg;
            var vRing = vec3<f32>(0.0);
            for (var s = 0; s < 48; s++) {
                let phi = dPhi * (f32(s) + 0.5);
                let cp = cos(phi);
                let sp = sin(phi);
                let lp = centre + vec3<f32>(ringR * cp, 0.0, ringR * sp);
                // Clockwise seen from +Y => positive Gamma jets UP
                // through the ring interior (verified at axis point).
                let tang = vec3<f32>(sp, 0.0, -cp);
                let gVar = mix(0.55, 1.45, vnoise(vec3<f32>(cp * 2.6 + 7.0, sp * 2.6, f32(i) * 3.71)));
                let dl = tang * (ringR * dPhi) * gVar;
                let rv = wp - lp;
                let denom = pow(dot(rv, rv) + sigma * sigma, 1.5);
                vRing += cross(dl, rv) / denom;
            }
            vel += vRing * (dvRing * 0.07957747); // Gamma / (4*pi)
        }
    }

    vel = clamp(vel, vec3<f32>(-25.0), vec3<f32>(25.0));
    textureStore(velOut, gid, vec4<f32>(vel, textureLoad(velIn, gid, 0).w));
}

@compute @workgroup_size(16, 4, 4)
fn explosionScal(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let h = cell();
    var s = textureLoad(scalIn, gid, 0);

    for (var i = 0; i < 2; i++) {
        let base = i * 4;
        let r0 = u.rows[base];
        let r1 = u.rows[base + 1];
        let r3 = u.rows[base + 3];
        let fuelStep = r3.x;
        let smokeStep = r3.y;
        let tempStep = r3.z;
        let ringStep = r3.w;
        if (fuelStep == 0.0 && smokeStep == 0.0 && tempStep == 0.0 && ringStep == 0.0) {
            continue;
        }
        if (fuelStep != 0.0 || smokeStep != 0.0 || tempStep != 0.0) {
            // Flash core: flat-ish hot centre, soft edge, patched by
            // coarse noise so ignition is lumpy, not a smooth ball.
            let coreR = max(r1.w, 1e-3);
            let dCore = length(wp - r1.xyz);
            let patchiness = vnoise(wp * 2.2 + vec3<f32>(f32(i) * 13.37));
            let prof = (1.0 - smoothstep(0.55 * coreR, coreR, dCore)) * mix(0.55, 1.35, patchiness);
            s.x += smokeStep * prof;
            s.y += fuelStep * prof;
            s.z += tempStep * prof;
        }
        if (ringStep != 0.0) {
            // Dust halo on the vortex-ring torus: distance to the
            // ring circle (ring_R about the vertical axis at ring_y).
            let r2 = u.rows[base + 2];
            let ringR = max(r2.z, 1e-3);
            let rel = wp - r0.xyz;
            let dr = length(rel.xz) - ringR;
            let dy = wp.y - r2.w;
            let dc = length(vec2<f32>(dr, dy));
            let width = max(2.0 * h, 0.10 * ringR);
            let prof = exp(-pow(dc / width, 2.0));
            s.x += ringStep * prof;
        }
    }

    s.x = max(s.x, 0.0);
    s.y = max(s.y, 0.0);
    s.z = clamp(s.z, 0.0, 2.0);
    textureStore(scalOut, gid, vec4<f32>(s.xyz, 0.0));
}
