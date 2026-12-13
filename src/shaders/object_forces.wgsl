// Force objects (issue #9), applied AFTER the pressure-projection
// subtract (its own pass right after gradient): a point attract/repel
// field is largely curl-free, so applying it in the forces pass lets
// the Jacobi projection cancel most of it before advection sees it.
// Here it survives into advectVel; the next substep's drag/walls/
// limiter and re-projection bound it. Disabled rows are all-zero and
// skipped BEFORE any arithmetic; with no forces configured this pass
// is an exact identity copy (load + store), keeping stock renders
// bit-identical — embedding the loop in gradient.wgsl measurably
// perturbed grid-96 presets through compiler reassociation.

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    var vel = loadVel(gid).xyz;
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
        } else if (kind > 1.5 && kind < 2.5) {
            // Line (issue #9): directional duct along the finite segment
            // position ± axis*halfLen. Distance is to the SEGMENT
            // (clamped projection), falloff reuses the point profile —
            // capsule-like rounded influence beyond the ends, no
            // singular direction on the segment itself.
            let axis = u.forces[b + 2u].xyz;
            let halfLen = max(u.forces[b + 1u].w, 0.0);
            let axial = dot(rel, axis);
            let clampedAxial = clamp(axial, -halfLen, halfLen);
            let closestRel = rel - axis * clampedAxial;
            let dSeg = length(closestRel);
            let u2 = dSeg / radius;
            f = axis * strength * (1.0 / (1.0 + u2 * u2));
        } else if (kind < 1.5) {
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
