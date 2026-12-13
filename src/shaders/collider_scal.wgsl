// Analytic colliders on scalars (issue #10): solids hold no smoke/
// fuel/temperature. Own pass after advectScalars (see collider_vel.wgsl
// header for why enforcement is isolated from the stock shaders).
// Identity copy when no collider is enabled; sources injection after
// this pass can refill an overlapping collider for one substep —
// don't overlap emitters and colliders (documented Phase-1 limit).
// Subtractive colliders (issue #33) are skipped here: their interior
// is pass-through — flagged channels die in collider_subtract.wgsl,
// unflagged channels flow through untouched.

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    var s = loadScalC(vec3<i32>(gid));
    if (insideCollider(wp)) {
        s = vec4<f32>(0.0);
    }
    textureStore(scalOut, gid, s);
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

fn insideCollider(wp: vec3<f32>) -> bool {
    for (var i = 0u; i < 4u; i++) {
        let b = i * 3u;
        if (u.colliders[b + 1u].w < 0.5) { continue; }
        // Subtractive colliders are non-solid (issue #33): no interior kill.
        let flags = u.collider_flags[i];
        if (flags.x > 0.5 || flags.y > 0.5) { continue; }
        if (colliderSdf(b, wp) < 0.0) { return true; }
    }
    return false;
}
