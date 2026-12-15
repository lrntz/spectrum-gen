// Per-face domain boundaries (issue #10): gated variant pass set.
//
// Dispatched ONLY when any face is non-Wall; the stock passes then
// stay untouched and all-Wall runs are bit-identical. The v1 attempt
// (reverted with d0abe78) only undid the soft-wall damping, while
// the pressure solve and advection sampling kept enforcing walls —
// here the boundary condition is applied where the solver actually
// enforces it:
//
//   boundaryVel     slot 1a: undoes the legacy soft-wall damping for
//                   non-Wall faces (Reflect/Open faces restore the
//                   undamped velocity; the BCs below do the rest).
//   divergenceBc    slot 2: ghost-texel velocity per face — Wall:
//                   interior (legacy); Reflect: edge texel with the
//                   normal component negated; Open: linear
//                   extrapolation (permits net outflow signal).
//   pressureBc      slot 3: Open faces are Dirichlet (p=0 at the
//                   face plane, ghost = -p_cell) — the only way an
//                   incompressible projection lets flux leave;
//                   Wall/Reflect keep legacy Neumann. This is what
//                   makes "Open" actually open.
//   gradientBc      slot 4: same pressure ghosts, so the correction
//                   velocity points out of Open faces and has zero
//                   normal component at Reflect/Wall faces.
//   advect*Bc       slots 5/6: backtrace positions are triangle-
//                   folded at Reflect faces (true mirror transport);
//                   scalars get a sponge fade at Open faces (fake
//                   exit over the last 2 cells; prevents the clamped-
//                   sampling edge-reservoir smear).
//   clearPressureBc zero pressure on BC-mode toggle (warm-start
//                   discontinuity would otherwise ring for seconds).
//
// Superset layout (unused slots dummy-bound per entry), mirroring
// the sim bind-group pattern: index ((vel*2+scal)*2+press)*2+divmode.
// Bindings: 0 uniform | 1 velIn | 2 scalIn | 3 pressIn | 4 divIn |
// 5 clamp sampler | 6 velOut | 7 scalOut | 8 pressOut | 9 divOut.
// Face codes: 0 wall, 1 open, 2 reflect. faces = [x-, x+, y-, y+],
// faces2 = [z-, z+, -, -].

struct BcU {
    // dt(s), sim time(s), cell size(world), domain size(world)
    gridDt: vec4<f32>,
    // nx, ny, nz, spare
    gridDim: vec4<u32>,
    faces: vec4<f32>,
    faces2: vec4<f32>,
    // smoke dissipation, fuel dissipation, temp cooling, spare
    decayBurn: vec4<f32>,
    // burn rate, heat release, smoke yield, spare
    burnRow: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: BcU;
@group(0) @binding(1) var velIn: texture_3d<f32>;
@group(0) @binding(2) var scalIn: texture_3d<f32>;
@group(0) @binding(3) var pressIn: texture_3d<f32>;
@group(0) @binding(4) var divIn: texture_3d<f32>;
@group(0) @binding(5) var clampSamp: sampler;
@group(0) @binding(6) var velOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(7) var scalOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(8) var pressOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(9) var divOut: texture_storage_3d<rgba16float, write>;

fn cell() -> f32 { return u.gridDt.z; }
fn domain() -> f32 { return u.gridDt.w; }
fn dt() -> f32 { return u.gridDt.x; }
fn grid() -> vec3<u32> { return u.gridDim.xyz; }

fn worldCenter(id: vec3<u32>) -> vec3<f32> {
    return (vec3<f32>(id) + vec3<f32>(0.5)) * cell();
}

fn inGrid(id: vec3<u32>) -> bool {
    return all(id < grid());
}

fn clampId(id: vec3<i32>) -> vec3<i32> {
    return clamp(id, vec3<i32>(0), vec3<i32>(grid()) - vec3<i32>(1));
}

fn faceCode(axis: u32, plus: bool) -> f32 {
    if (axis == 0u) { return select(u.faces.x, u.faces.y, plus); }
    if (axis == 1u) { return select(u.faces.z, u.faces.w, plus); }
    return select(u.faces2.x, u.faces2.y, plus);
}

fn faceNonWall(axis: u32, plus: bool) -> f32 {
    return select(0.0, 1.0, faceCode(axis, plus) != 0.0);
}

fn loadVelComp(id: vec3<i32>, axis: u32) -> f32 {
    let v = textureLoad(velIn, vec3<u32>(id), 0);
    return select(select(v.x, v.y, axis == 1u), v.z, axis == 2u);
}

fn loadPress(id: vec3<i32>) -> f32 {
    return textureLoad(pressIn, vec3<u32>(id), 0).x;
}

// Ghost-texel velocity component along `axis` at neighbour `id+off`.
fn velGhost(id: vec3<i32>, off: vec3<i32>, axis: u32) -> f32 {
    let n = vec3<i32>(grid());
    let nid = id + off;
    if (all(nid >= vec3<i32>(0)) && all(nid < n)) {
        return loadVelComp(nid, axis);
    }
    let plus = nid[axis] >= n[axis];
    let code = faceCode(axis, plus);
    let edge = clampId(nid);
    if (code > 1.5) {
        // Reflect: edge texel, normal (this axis) component negated.
        return -loadVelComp(edge, axis);
    }
    if (code > 0.5) {
        // Open: linear extrapolation from edge + next interior texel.
        let inner = clampId(id - off);
        return 2.0 * loadVelComp(edge, axis) - loadVelComp(inner, axis);
    }
    // Wall: legacy clamped neighbour.
    return loadVelComp(edge, axis);
}

// Ghost pressure at neighbour `id+off` (Dirichlet at Open faces).
fn pressGhost(id: vec3<i32>, off: vec3<i32>, axis: u32) -> f32 {
    let n = vec3<i32>(grid());
    let nid = id + off;
    if (all(nid >= vec3<i32>(0)) && all(nid < n)) {
        return loadPress(nid);
    }
    let plus = nid[axis] >= n[axis];
    if (faceCode(axis, plus) > 0.5 && faceCode(axis, plus) < 1.5) {
        // Open: p = 0 at the face plane -> ghost mirrors negated.
        return -loadPress(id);
    }
    // Wall/Reflect: Neumann (ghost = interior), as legacy.
    return loadPress(clampId(nid));
}

fn triFold(x: f32, len: f32) -> f32 {
    let period = 2.0 * len;
    let m = x - floor(x / period) * period;
    return select(m, period - m, m > len);
}

fn foldPos(p: vec3<f32>) -> vec3<f32> {
    var q = p;
    let len = domain();
    if (faceCode(0u, false) > 1.5 || faceCode(0u, true) > 1.5) { q.x = triFold(p.x, len); }
    if (faceCode(1u, false) > 1.5 || faceCode(1u, true) > 1.5) { q.y = triFold(p.y, len); }
    if (faceCode(2u, false) > 1.5 || faceCode(2u, true) > 1.5) { q.z = triFold(p.z, len); }
    return q;
}

// Scalar sponge at Open faces: fade to 0 across the last 2 cells
// (and exactly 0 for samples that backtraced outside the domain).
fn spongeFactor(p: vec3<f32>) -> f32 {
    var f = 1.0;
    let len = domain();
    let w = cell() * 2.0;
    if (faceCode(0u, false) > 0.5 && faceCode(0u, false) < 1.5) { f *= smoothstep(0.0, w, p.x); }
    if (faceCode(0u, true) > 0.5 && faceCode(0u, true) < 1.5) { f *= smoothstep(0.0, w, len - p.x); }
    if (faceCode(1u, false) > 0.5 && faceCode(1u, false) < 1.5) { f *= smoothstep(0.0, w, p.y); }
    if (faceCode(1u, true) > 0.5 && faceCode(1u, true) < 1.5) { f *= smoothstep(0.0, w, len - p.y); }
    if (faceCode(2u, false) > 0.5 && faceCode(2u, false) < 1.5) { f *= smoothstep(0.0, w, p.z); }
    if (faceCode(2u, true) > 0.5 && faceCode(2u, true) < 1.5) { f *= smoothstep(0.0, w, len - p.z); }
    return f;
}

// boundaryVel: undo the legacy soft-wall damping (forces.wgsl
// lines 71-81 factors recomputed identically) for non-Wall faces,
// with proximity weights so untouched regions keep the legacy
// values exactly. Reflect faces get their behaviour from the
// divergence/gradient/advection ghosts below, not from a flip here.
@compute @workgroup_size(16, 4, 4)
fn boundaryVel(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let h = cell();
    let dom = domain();
    var vel = textureLoad(velIn, gid, 0).xyz;

    let wall = min(min(wp.x, dom - wp.x), min(wp.z, dom - wp.z));
    let sideFactor = mix(0.15, 1.0, smoothstep(0.0, h * 2.5, wall));
    let floorFactor = mix(0.05, 1.0, smoothstep(0.0, h * 1.5, wp.y));
    let ceilFactor = mix(0.35, 1.0, smoothstep(dom, dom - h * 4.0, wp.y));

    // Ceiling legacy factor scaled ALL components.
    let wyPlus = faceNonWall(1u, true) * (1.0 - smoothstep(0.0, h * 4.0, dom - wp.y));
    vel /= mix(1.0, ceilFactor, wyPlus);
    // Floor legacy factor scaled vel.y.
    let wyMinus = faceNonWall(1u, false) * (1.0 - smoothstep(0.0, h * 1.5, wp.y));
    vel.y /= mix(1.0, floorFactor, wyMinus);
    // Side legacy factor scaled vel.x / vel.z (coupled min distance).
    let wx = max(
        faceNonWall(0u, false) * (1.0 - smoothstep(0.0, h * 2.5, wp.x)),
        faceNonWall(0u, true) * (1.0 - smoothstep(0.0, h * 2.5, dom - wp.x)));
    vel.x /= mix(1.0, sideFactor, wx);
    let wz = max(
        faceNonWall(2u, false) * (1.0 - smoothstep(0.0, h * 2.5, wp.z)),
        faceNonWall(2u, true) * (1.0 - smoothstep(0.0, h * 2.5, dom - wp.z)));
    vel.z /= mix(1.0, sideFactor, wz);

    vel = clamp(vel, vec3<f32>(-25.0), vec3<f32>(25.0));
    textureStore(velOut, gid, vec4<f32>(vel, textureLoad(velIn, gid, 0).w));
}

@compute @workgroup_size(16, 4, 4)
fn divergenceBc(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    let h = cell();
    let vxR = velGhost(id, vec3<i32>(1, 0, 0), 0u);
    let vxL = velGhost(id, vec3<i32>(-1, 0, 0), 0u);
    let vyU = velGhost(id, vec3<i32>(0, 1, 0), 1u);
    let vyD = velGhost(id, vec3<i32>(0, -1, 0), 1u);
    let vzF = velGhost(id, vec3<i32>(0, 0, 1), 2u);
    let vzB = velGhost(id, vec3<i32>(0, 0, -1), 2u);
    let div = 0.5 / h * ((vxR - vxL) + (vyU - vyD) + (vzF - vzB));
    textureStore(divOut, gid, vec4<f32>(div, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(16, 4, 4)
fn pressureBc(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    let h = cell();
    let pL = pressGhost(id, vec3<i32>(-1, 0, 0), 0u);
    let pR = pressGhost(id, vec3<i32>(1, 0, 0), 0u);
    let pD = pressGhost(id, vec3<i32>(0, -1, 0), 1u);
    let pU = pressGhost(id, vec3<i32>(0, 1, 0), 1u);
    let pB = pressGhost(id, vec3<i32>(0, 0, -1), 2u);
    let pF = pressGhost(id, vec3<i32>(0, 0, 1), 2u);
    let div = textureLoad(divIn, gid, 0).x;
    let p = (pL + pR + pD + pU + pB + pF - div * h * h) / 6.0;
    textureStore(pressOut, gid, vec4<f32>(p, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(16, 4, 4)
fn gradientBc(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    let h = cell();
    let gx = (pressGhost(id, vec3<i32>(1, 0, 0), 0u) - pressGhost(id, vec3<i32>(-1, 0, 0), 0u)) / (2.0 * h);
    let gy = (pressGhost(id, vec3<i32>(0, 1, 0), 1u) - pressGhost(id, vec3<i32>(0, -1, 0), 1u)) / (2.0 * h);
    let gz = (pressGhost(id, vec3<i32>(0, 0, 1), 2u) - pressGhost(id, vec3<i32>(0, 0, -1), 2u)) / (2.0 * h);
    let vel = textureLoad(velIn, gid, 0).xyz - vec3<f32>(gx, gy, gz);
    textureStore(velOut, gid, vec4<f32>(vel, textureLoad(velIn, gid, 0).w));
}

@compute @workgroup_size(16, 4, 4)
fn advectVelBc(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let velC = textureLoad(velIn, gid, 0).xyz;
    let back = foldPos(wp - velC * dt());
    let v = textureSampleLevel(velIn, clampSamp, back / domain(), 0.0).xyz;
    textureStore(velOut, gid, vec4<f32>(v, 0.0));
}

@compute @workgroup_size(16, 4, 4)
fn advectScalarsBc(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let velC = textureLoad(velIn, gid, 0).xyz;
    let back = foldPos(wp - velC * dt());
    var s = textureSampleLevel(scalIn, clampSamp, back / domain(), 0.0);
    let dti = dt();

    var smoke = s.x;
    var fuel = s.y;
    var temp = s.z;

    // Combustion identical to advectScalars (advect.wgsl).
    let burnAmt = u.burnRow.x * dti * fuel * clamp(temp, 0.0, 1.0);
    fuel = max(fuel - burnAmt, 0.0);
    temp += u.burnRow.y * burnAmt;
    smoke += u.burnRow.z * burnAmt;

    // Decay identical to advectScalars.
    smoke *= exp(-u.decayBurn.x * dti);
    fuel *= exp(-u.decayBurn.y * 3.0 * dti);
    temp *= exp(-u.decayBurn.z * dti);

    // Open-face sponge (samples that exited carry nothing back in).
    let sponge = spongeFactor(back);
    smoke *= sponge;
    fuel *= sponge;
    temp *= sponge;

    smoke = max(smoke, 0.0);
    temp = clamp(temp, 0.0, 2.0);
    textureStore(scalOut, gid, vec4<f32>(smoke, fuel, temp, 0.0));
}

@compute @workgroup_size(16, 4, 4)
fn clearPressureBc(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    textureStore(pressOut, gid, vec4<f32>(0.0));
}
