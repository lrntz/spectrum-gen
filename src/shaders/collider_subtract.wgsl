// Subtractive colliders (issue #33): flagged channels that reach a
// collider's contact band (surface ± 2 cells, matching the velocity
// band in collider_vel.wgsl) are removed entirely. A subtractive
// collider is non-solid (collider_vel/collider_scal skip it): the
// flow passes through and flagged channels disappear on contact;
// unflagged channels flow through untouched. Own pass after
// sources (see collider_vel.wgsl header for why enforcement is
// isolated from the stock shaders), so freshly injected smoke/flame
// is scrubbed the same substep — don't overlap emitters with
// subtractive colliders. Dispatched only when an enabled collider
// has a subtract flag set; otherwise the command stream is unchanged.
//
// Channel semantics (scalars x=smoke, y=fuel, z=temperature):
//   subtract_smoke -> s.x = 0 (flame keeps burning; burn keeps
//                     producing smoke, scrubbed on contact)
//   subtract_flame -> s.y = 0 and s.z = 0 (no fuel to reignite, no
//                     residual heat/buoyancy; smoke passes on cold)

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    var s = loadScalC(vec3<i32>(gid));
    let band = cell() * 2.0;
    for (var i = 0u; i < 4u; i++) {
        let b = i * 3u;
        if (u.colliders[b + 1u].w < 0.5) { continue; }
        let flags = u.collider_flags[i];
        if (flags.x < 0.5 && flags.y < 0.5) { continue; }
        if (colliderSdf(b, wp) >= band) { continue; }
        if (flags.x > 0.5) { s.x = 0.0; }
        if (flags.y > 0.5) { s.y = 0.0; s.z = 0.0; }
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
