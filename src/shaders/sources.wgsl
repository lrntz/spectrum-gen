// Emitter injection: adds fuel/smoke/heat and a swirling up-draught to the
// advected fields (into the ping-pong slots).

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    var vel = loadVel(gid).xyz;
    var s = loadScalC(vec3<i32>(gid));
    let dti = dt();
    let h = cell();

    for (var i = 0; i < 4; i++) {
        let base = i * 4;
        let ePos = u.emitters[base].xyz;
        let radius = max(u.emitters[base].w, 0.001);
        let fuel = u.emitters[base + 1].x;
        let smokeIn = u.emitters[base + 1].y;
        let tempIn = u.emitters[base + 1].z;
        let rate = u.emitters[base + 1].w;
        let swirl = u.emitters[base + 2].x;
        let enabled = u.emitters[base + 2].y;
        if (enabled < 0.5 || rate <= 0.0) { continue; }

        let rel = wp - ePos;
        // Squashed ellipsoid falloff sitting on the emitter base.
        let radii = vec3<f32>(radius, max(radius * 0.45, h * 1.5), radius);
        let dEll = length(rel / radii);
        if (dEll > 1.2) { continue; }
        let fall = smoothstep(1.0, 0.25, dEll);
        let inject = fall * rate * dti;

        s.x += smokeIn * inject * 2.2;
        s.y += fuel * inject * 2.2;
        s.z += tempIn * inject * 2.8;

        // Tangential swirl + gentle initial up-draught.
        let relXZ = vec3<f32>(rel.x, 0.0, rel.z);
        let rLen = max(length(relXZ), 1e-4);
        let tangent = vec3<f32>(-relXZ.z, 0.0, relXZ.x) / rLen;
        vel += tangent * swirl * fall * dti * 6.0;
        vel.y += fall * rate * dti * 2.4;
        // Slight inward pull at the rim keeps the column coherent.
        vel -= (relXZ / rLen) * fall * dti * 0.4;
    }

    s.x = max(s.x, 0.0);
    s.y = max(s.y, 0.0);
    s.z = clamp(s.z, 0.0, 2.0);
    vel = clamp(vel, vec3<f32>(-25.0), vec3<f32>(25.0));

    // Store |curl(vel)| in velOut.w for the NEXT substep's forces pass:
    // vorticity confinement needs |omega| at the 6 neighbours, which
    // used to cost 6 extra curl evaluations (36 loads) per cell there.
    // Computed here from the input velocity field (6 loads, once); the
    // only divergence from the old exact form is that it ignores the
    // emitter delta added above (localized, negligible for a forcing
    // gradient term).
    var vortMag = 0.0;
    if (u.decay.w > 0.001) {
        let id = vec3<i32>(gid);
        let inv2h = 1.0 / (2.0 * h);
        let vxR = loadVelC(id + vec3<i32>(1, 0, 0)).xyz;
        let vxL = loadVelC(id - vec3<i32>(1, 0, 0)).xyz;
        let vyU = loadVelC(id + vec3<i32>(0, 1, 0)).xyz;
        let vyD = loadVelC(id - vec3<i32>(0, 1, 0)).xyz;
        let vzF = loadVelC(id + vec3<i32>(0, 0, 1)).xyz;
        let vzB = loadVelC(id - vec3<i32>(0, 0, 1)).xyz;
        let curl = vec3<f32>(
            (vzF.y - vzB.y - (vyU.z - vyD.z)) * inv2h,
            (vxR.z - vxL.z - (vzF.x - vzB.x)) * inv2h,
            (vyU.x - vyD.x - (vxR.y - vxL.y)) * inv2h,
        );
        vortMag = length(curl);
    }

    textureStore(scalOut, gid, vec4<f32>(s.xyz, 0.0));
    textureStore(velOut, gid, vec4<f32>(vel, vortMag));
}
