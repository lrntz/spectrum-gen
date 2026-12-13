// Buoyancy + curl-noise turbulence + wind + vorticity confinement + drag.
// (Force objects live in gradient.wgsl — post-projection, issue #9.)
// Reads velocity/scalars, writes updated velocity (ping-pong slot).

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    var vel = loadVel(gid).xyz;
    let scal = loadScalC(id);
    let temp = clamp(scal.z, 0.0, 1.6);
    let h = cell();
    let dti = dt();
    let wp = worldCenter(gid);

    var force = vec3<f32>(0.0);
    // Buoyancy: hot gas accelerates upwards.
    force.y += u.buoyDrag.x * temp;
    // Wind.
    force += u.turbWind.yzw;

    // Curl of the (tileable) noise texture -> divergence-free turbulence.
    // Vector potential N = (noise.r, noise.g, noise.b);
    // curl(N) estimated with central differences in texture space.
    let turbScale = u.buoyDrag.w;
    let q = wp * (turbScale / domain())
        + vec3<f32>(-simTime() * u.turbWind.x * 0.30, -simTime() * u.turbWind.x * 0.70, 0.0);
    // Finite-difference step = 1.5 cells in q-space, so the stencil tracks
    // the grid (not the texture) as turbulence scale changes.
    let e = 1.5 * turbScale / f32(grid().x);
    let dnx = gradNoise(q, vec3<f32>(1.0, 0.0, 0.0), e); // dN/dx
    let dny = gradNoise(q, vec3<f32>(0.0, 1.0, 0.0), e); // dN/dy
    let dnz = gradNoise(q, vec3<f32>(0.0, 0.0, 1.0), e); // dN/dz
    // curl = (dNz/dy - dNy/dz, dNx/dz - dNz/dx, dNy/dx - dNx/dy)
    let curlNoise = vec3<f32>(
        dny.z - dnz.y,
        dnz.x - dnx.z,
        dnx.y - dny.x,
    );
    // Amplitude scales with turbScale/domain (derived wrt world space):
    // small scale = gentle large swirls, large scale = strong fine grain.
    // At the default scale (3) this matches the previous 1.4 multiplier.
    var turbForce = curlNoise * (turbScale / domain()) * u.buoyDrag.z * 3.5;
    let turbLen = length(turbForce);
    if (turbLen > 20.0) { turbForce *= 20.0 / turbLen; }
    force += turbForce;

    // Vorticity confinement (Fedkiw et al.): F = eps * (grad|omega|_hat x omega).
    // The normalised gradient keeps the force ~linear in |omega| instead of
    // quadratic (the raw cross form was crushed by the h^2 conversion and
    // clamped away), so the slider visibly feeds small eddies.
    let vort = u.decay.w;
    if (vort > 0.001) {
        let omega = curlVel(id, h);
        // |omega| gradient from vel.w (stored by sources last substep) —
        // replaces 6 extra curlVel evaluations (36 loads) per cell.
        let gx = loadVelC(id + vec3<i32>(1, 0, 0)).w - loadVelC(id - vec3<i32>(1, 0, 0)).w;
        let gy = loadVelC(id + vec3<i32>(0, 1, 0)).w - loadVelC(id - vec3<i32>(0, 1, 0)).w;
        let gz = loadVelC(id + vec3<i32>(0, 0, 1)).w - loadVelC(id - vec3<i32>(0, 0, 1)).w;
        let gradW = vec3<f32>(gx, gy, gz);
        let gN = gradW / (length(gradW) + 1e-4);
        var conf = vort * cross(gN, omega) * h * 4.0;
        let confLen = length(conf);
        if (confLen > 8.0) { conf *= 8.0 / confLen; }
        force += conf;
    }

    vel += force * dti;
    // Exponential drag.
    vel *= exp(-u.buoyDrag.y * dti);

    // Soft walls: damp velocity near the domain sides and floor so the
    // plume does not smear along boundaries (ceiling stays open-ish).
    let wall = min(min(wp.x, domain() - wp.x), min(wp.z, domain() - wp.z));
    let wallK = smoothstep(0.0, h * 2.5, wall);
    vel.x *= mix(0.15, 1.0, wallK);
    vel.z *= mix(0.15, 1.0, wallK);
    let floorK = smoothstep(0.0, h * 1.5, wp.y);
    vel.y *= mix(0.05, 1.0, floorK);
    let ceilK = smoothstep(domain(), domain() - h * 4.0, wp.y);
    vel *= mix(0.35, 1.0, ceilK);

    // Colliders (issue #10): last word in this pass; re-applied after
    // advection (advect.wgsl) because projection/advection can leak
    // velocity back into solids between here and the next substep.
    vel = applyColliders(wp, vel);

    // Hard limiter: keeps any residual instability from propagating.
    vel = clamp(vel, vec3<f32>(-25.0), vec3<f32>(25.0));

    textureStore(velOut, gid, vec4<f32>(vel, 0.0));
}

fn gradNoise(q: vec3<f32>, axis: vec3<f32>, e: f32) -> vec3<f32> {
    let p = textureSampleLevel(noiseTex, repeatSamp, q + axis * e, 0.0).xyz;
    let m = textureSampleLevel(noiseTex, repeatSamp, q - axis * e, 0.0).xyz;
    return (p - m) / (2.0 * e);
}

fn curlVel(id: vec3<i32>, h: f32) -> vec3<f32> {
    let vxR = loadVelC(id + vec3<i32>(1, 0, 0)).xyz;
    let vxL = loadVelC(id - vec3<i32>(1, 0, 0)).xyz;
    let vyU = loadVelC(id + vec3<i32>(0, 1, 0)).xyz;
    let vyD = loadVelC(id - vec3<i32>(0, 1, 0)).xyz;
    let vzF = loadVelC(id + vec3<i32>(0, 0, 1)).xyz;
    let vzB = loadVelC(id - vec3<i32>(0, 0, 1)).xyz;
    let inv2h = 1.0 / (2.0 * h);
    return vec3<f32>(
        (vzF.y - vzB.y - (vyU.z - vyD.z)) * inv2h,
        (vxR.z - vxL.z - (vzF.x - vzB.x)) * inv2h,
        (vyU.x - vyD.x - (vxR.y - vxL.y)) * inv2h,
    );
}
