// Explosions (issue #35): one-shot radial blasts, applied in two
// gated passes so stock shaders stay bit-identical when no
// explosion is active (same isolation pattern as colliders):
//   explosionVel — post-projection radial impulse (a pre-projection
//     radial field is curl-free and mostly projected away, the
//     issue #9 lesson from object_forces.wgsl).
//   explosionScal — fuel/smoke/temp deposition inside the shock
//     front, after sources so the same substep's advection cannot
//     smear it backward; subtractive colliders after it can still
//     scrub blast products on contact.
// Rows per explosion (host-packed in engine.rs):
//   [pos.xyz, radius] [strength, enabled, age_s, envelope]
//   [fuel, smoke, temp, front_radius]
// Shell profile `u*exp(1-u)` peaks at the front and is zero at the
// centre (no singular direction); deposition uses a core falloff.

fn explosionShell(wp: vec3<f32>, base: u32) -> vec3<f32> {
    let pos = u.explosions[base].xyz;
    let front = max(u.explosions[base + 2u].w, 1e-3);
    let rel = wp - pos;
    let d = length(rel);
    let dir = rel / max(d, 1e-4);
    let uu = d / front;
    let shell = uu * exp(1.0 - uu);
    return dir * shell;
}

@compute @workgroup_size(16, 4, 4)
fn explosionVel(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    var vel = loadVel(gid).xyz;
    let wp = worldCenter(gid);
    let dti = dt();
    for (var i = 0u; i < 2u; i++) {
        let b = i * 3u;
        if (u.explosions[b + 1u].y < 0.5) { continue; }
        let strength = u.explosions[b + 1u].x;
        let env = u.explosions[b + 1u].w;
        vel += explosionShell(wp, b) * strength * env * dti;
    }
    vel = clamp(vel, vec3<f32>(-25.0), vec3<f32>(25.0));
    textureStore(velOut, gid, vec4<f32>(vel, 0.0));
}

@compute @workgroup_size(16, 4, 4)
fn explosionScal(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    var s = loadScalC(vec3<i32>(gid));
    let wp = worldCenter(gid);
    let dti = dt();
    for (var i = 0u; i < 2u; i++) {
        let b = i * 3u;
        if (u.explosions[b + 1u].y < 0.5) { continue; }
        let env = u.explosions[b + 1u].w;
        let pos = u.explosions[b].xyz;
        let front = max(u.explosions[b + 2u].w, 1e-3);
        let d = length(wp - pos);
        // Core falloff: hot centre, fading to zero at the front.
        let core = 1.0 - smoothstep(front * 0.15, front * 0.7, d);
        let inject = core * env * dti;
        s.x += u.explosions[b + 2u].y * inject * 2.2;
        s.y += u.explosions[b + 2u].x * inject * 2.2;
        s.z += u.explosions[b + 2u].z * inject * 2.8;
    }
    s.x = max(s.x, 0.0);
    s.y = max(s.y, 0.0);
    s.z = clamp(s.z, 0.0, 2.0);
    textureStore(scalOut, gid, vec4<f32>(s.xyz, 0.0));
}
