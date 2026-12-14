// Per-face domain boundary modes (issue #10 remainder), applied
// right after the forces pass (which applies the legacy soft-wall
// damping) and before divergence. Dispatched only when at least
// one face is not Wall, so stock presets never dispatch it and
// stay bit-identical (same isolation pattern as colliders).
//
// v1 semantics (documented limits):
// - Open: divide the normal component back out of the legacy
//   damping factor near that face (restores the pre-damp
//   velocity; the ceiling's legacy factor applies to all
//   components, so open ceiling restores all of them).
// - Reflect: blend the normal component toward its negated,
//   undamped value inside the legacy damping band (smooth at
//   the band edge; the pressure solve smooths the rest).
// - Pressure neighbour-clamp and advect backtrace sampling stay
//   wall-like for every mode in v1 — true outflow/reflection in
//   the transport step is a follow-up.
//
// Codes packed in u.domain_bc: [x-, x+, y-, y+] [z-, z+, 0, 0],
// 0 = wall (legacy), 1 = open, 2 = reflect.

@compute @workgroup_size(16, 4, 4)
fn boundaryPass(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    var vel = loadVel(gid).xyz;
    let wp = worldCenter(gid);
    let h = cell();
    let dom = domain();

    // x- / x+ faces (legacy side factor uses smoothstep over 2.5 cells).
    let distXm = wp.x;
    let distXp = dom - wp.x;
    let bxm = u.domain_bc[0].x;
    let bxp = u.domain_bc[0].y;
    if (bxm > 0.5) {
        let f = mix(0.15, 1.0, smoothstep(0.0, h * 2.5, distXm));
        if (bxm > 1.5) {
            let band = 1.0 - smoothstep(0.0, h * 2.5, distXm);
            vel.x = mix(vel.x, -vel.x / f, band);
        } else {
            vel.x /= f;
        }
    }
    if (bxp > 0.5) {
        let f = mix(0.15, 1.0, smoothstep(0.0, h * 2.5, distXp));
        if (bxp > 1.5) {
            let band = 1.0 - smoothstep(0.0, h * 2.5, distXp);
            vel.x = mix(vel.x, -vel.x / f, band);
        } else {
            vel.x /= f;
        }
    }

    // z- / z+ faces.
    let distZm = wp.z;
    let distZp = dom - wp.z;
    let bzm = u.domain_bc[1].x;
    let bzp = u.domain_bc[1].y;
    if (bzm > 0.5) {
        let f = mix(0.15, 1.0, smoothstep(0.0, h * 2.5, distZm));
        if (bzm > 1.5) {
            let band = 1.0 - smoothstep(0.0, h * 2.5, distZm);
            vel.z = mix(vel.z, -vel.z / f, band);
        } else {
            vel.z /= f;
        }
    }
    if (bzp > 0.5) {
        let f = mix(0.15, 1.0, smoothstep(0.0, h * 2.5, distZp));
        if (bzp > 1.5) {
            let band = 1.0 - smoothstep(0.0, h * 2.5, distZp);
            vel.z = mix(vel.z, -vel.z / f, band);
        } else {
            vel.z /= f;
        }
    }

    // y- (floor, legacy factor over 1.5 cells).
    let bym = u.domain_bc[0].z;
    if (bym > 0.5) {
        let f = mix(0.05, 1.0, smoothstep(0.0, h * 1.5, wp.y));
        if (bym > 1.5) {
            let band = 1.0 - smoothstep(0.0, h * 1.5, wp.y);
            vel.y = mix(vel.y, -vel.y / f, band);
        } else {
            vel.y /= f;
        }
    }

    // y+ (ceiling, legacy factor over 4 cells applies to all components).
    let byp = u.domain_bc[0].w;
    if (byp > 0.5) {
        let ceilK = 1.0 - smoothstep(dom - h * 4.0, dom, wp.y);
        let f = mix(0.35, 1.0, ceilK);
        if (byp > 1.5) {
            let band = 1.0 - smoothstep(dom - h * 4.0, dom, wp.y);
            vel.y = mix(vel.y, -vel.y / f, band);
        } else {
            vel /= f;
        }
    }

    vel = clamp(vel, vec3<f32>(-25.0), vec3<f32>(25.0));
    textureStore(velOut, gid, vec4<f32>(vel, 0.0));
}
