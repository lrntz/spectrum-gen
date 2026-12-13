// Pressure projection: velocity -= grad(p), then force objects (#9).

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    let h = cell();
    let gx = (loadPressC(id + vec3<i32>(1, 0, 0)).x - loadPressC(id - vec3<i32>(1, 0, 0)).x) / (2.0 * h);
    let gy = (loadPressC(id + vec3<i32>(0, 1, 0)).x - loadPressC(id - vec3<i32>(0, 1, 0)).x) / (2.0 * h);
    let gz = (loadPressC(id + vec3<i32>(0, 0, 1)).x - loadPressC(id - vec3<i32>(0, 0, 1)).x) / (2.0 * h);
    var vel = loadVel(gid).xyz - vec3<f32>(gx, gy, gz);

    // Force objects (issue #9) applied AFTER the projection subtract:
    // a point attract/repel field is largely curl-free, so applying it
    // in the forces pass lets this projection cancel most of it before
    // advection ever sees it. Here it survives into advectVel; the
    // next substep's drag/walls/limiter and re-projection bound it.
    // Disabled rows are all-zero and skipped BEFORE any arithmetic;
    // with no forces configured every iteration continues and `vel`
    // is bit-identical to the stock projection output.
    let wp = worldCenter(gid);
    let dti = dt();
    for (var i = 0u; i < 8u; i++) {
        let b = i * 3u;
        if (u.forces[b + 1u].z < 0.5) { continue; }
        let fpos = u.forces[b].xyz;
        let radius = max(u.forces[b].w, 0.001);
        let strength = u.forces[b + 1u].x;
        let kind = u.forces[b + 1u].y;
        let rel = wp - fpos;
        var f = vec3<f32>(0.0);
        if (kind < 0.5) {
            // Point: finite-at-centre gravity-like falloff; long tail
            // by design (10% of centre value at 3 radii).
            let d = length(rel);
            let dir = rel / max(d, 1e-4);
            let u2 = d / radius;
            f = dir * strength * (1.0 / (1.0 + u2 * u2));
        } else {
            // Vortex: tangential swirl about the axis line through fpos.
            // Profile u*exp(1-u): 0 on the axis (no singular direction),
            // peaks at rho=radius, exponential tail outside.
            let axis = u.forces[b + 2u].xyz;
            let axial = dot(rel, axis);
            let perp = rel - axis * axial;
            let rho = length(perp);
            let tangent = cross(perp, axis) / max(rho, 1e-4);
            let u2 = rho / radius;
            let prof = u2 * exp(1.0 - u2);
            let halfLen = u.forces[b + 1u].w;
            var axialFall = 1.0;
            if (halfLen > 0.0) {
                axialFall = 1.0 - smoothstep(halfLen, halfLen + radius, abs(axial));
            }
            f = tangent * strength * prof * axialFall;
        }
        let fl = length(f);
        if (fl > 150.0) { f *= 150.0 / fl; }
        vel += f * dti;
    }

    textureStore(velOut, gid, vec4<f32>(vel, 0.0));
}
