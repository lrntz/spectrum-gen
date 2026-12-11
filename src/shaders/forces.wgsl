// Buoyancy + curl-noise turbulence + wind + vorticity confinement + drag.
// Reads velocity/scalars, writes updated velocity (ping-pong slot).

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    var vel = loadVel(gid).xyz;
    let scal = loadScalC(id);
    let temp = clamp(scal.z, 0.0, 1.6);
    let h = cell();
    let dti = dt();

    var force = vec3<f32>(0.0);
    // Buoyancy: hot gas accelerates upwards.
    force.y += u.buoyDrag.x * temp;
    // Wind.
    force += u.turbWind.yzw;

    // Curl of the (tileable) noise texture -> divergence-free turbulence.
    // Vector potential N = (noise.r, noise.g, noise.b);
    // curl(N) estimated with central differences in texture space.
    let turbScale = u.buoyDrag.w;
    let q = worldCenter(gid) * (turbScale / domain())
        + vec3<f32>(-simTime() * u.turbWind.x * 0.045, -simTime() * u.turbWind.x * 0.11, 0.0);
    let e = 1.5 / f32(grid().x);
    let inv2e = 1.0 / (2.0 * e);
    let dnx = gradNoise(q, vec3<f32>(1.0, 0.0, 0.0), e); // dN/dx
    let dny = gradNoise(q, vec3<f32>(0.0, 1.0, 0.0), e); // dN/dy
    let dnz = gradNoise(q, vec3<f32>(0.0, 0.0, 1.0), e); // dN/dz
    _ = inv2e;
    // curl = (dNz/dy - dNy/dz, dNx/dz - dNz/dx, dNy/dx - dNx/dy)
    let curlNoise = vec3<f32>(
        dny.z - dnz.y,
        dnz.x - dnx.z,
        dnx.y - dny.x,
    );
    var turbForce = curlNoise * u.buoyDrag.z * 1.4;
    let turbLen = length(turbForce);
    if (turbLen > 8.0) { turbForce *= 8.0 / turbLen; }
    force += turbForce;

    // Vorticity confinement: F = eps * (omega x grad|omega|)
    let vort = u.decay.w;
    if (vort > 0.001) {
        let omega = curlVel(id, h);
        let wmag = length(omega);
        let gx = length(curlVel(id + vec3<i32>(1, 0, 0), h)) - length(curlVel(id - vec3<i32>(1, 0, 0), h));
        let gy = length(curlVel(id + vec3<i32>(0, 1, 0), h)) - length(curlVel(id - vec3<i32>(0, 1, 0), h));
        let gz = length(curlVel(id + vec3<i32>(0, 0, 1), h)) - length(curlVel(id - vec3<i32>(0, 0, 1), h));
        let gradW = vec3<f32>(gx, gy, gz) / (2.0 * h);
        // Grid-unit confinement converted to world units: F_world = eps*h^2*cross_w.
        // Clamped: the raw term grows quadratically with vel and is unstable.
        var conf = vort * cross(omega, gradW) * h * h;
        let confLen = length(conf);
        if (confLen > 4.0) { conf *= 4.0 / confLen; }
        force += conf;
    }

    vel += force * dti;
    // Exponential drag.
    vel *= exp(-u.buoyDrag.y * dti);

    // Soft walls: damp velocity near the domain sides and floor so the
    // plume does not smear along boundaries (ceiling stays open-ish).
    let wp = worldCenter(gid);
    let wall = min(min(wp.x, domain() - wp.x), min(wp.z, domain() - wp.z));
    let wallK = smoothstep(0.0, h * 2.5, wall);
    vel.x *= mix(0.15, 1.0, wallK);
    vel.z *= mix(0.15, 1.0, wallK);
    let floorK = smoothstep(0.0, h * 1.5, wp.y);
    vel.y *= mix(0.05, 1.0, floorK);
    let ceilK = smoothstep(domain(), domain() - h * 4.0, wp.y);
    vel *= mix(0.35, 1.0, ceilK);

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
