// Analytic colliders on velocity (issue #10), own pass so the stock
// forces/advect shaders stay bit-identical (embedding the enforcement
// perturbed grid-96 presets through compiler reassociation — measured
// during development). Dispatched after forces and after advectVel:
// projection/advection can leak velocity back into solids between
// enforcement points. Identity copy when no collider is enabled.
// Subtractive colliders (issue #33) are skipped: they are non-solid
// absorbers — flow passes through instead of deflecting, and
// collider_subtract.wgsl removes the flagged channels on contact.

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let vel0 = loadVel(gid).xyz;
    textureStore(velOut, gid, vec4<f32>(applyColliders(wp, vel0), 0.0));
}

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
        // Subtractive = pass-through absorber, not a solid (issue #33).
        let flags = u.collider_flags[i];
        if (flags.x > 0.5 || flags.y > 0.5) { continue; }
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
