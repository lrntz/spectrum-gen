// Divergence of the velocity field (central differences), for the
// pressure Poisson solve.  Writes divOut.x.

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    let h = cell();
    let vxR = loadVelC(id + vec3<i32>(1, 0, 0)).x;
    let vxL = loadVelC(id - vec3<i32>(1, 0, 0)).x;
    let vyU = loadVelC(id + vec3<i32>(0, 1, 0)).y;
    let vyD = loadVelC(id - vec3<i32>(0, 1, 0)).y;
    let vzF = loadVelC(id + vec3<i32>(0, 0, 1)).z;
    let vzB = loadVelC(id - vec3<i32>(0, 0, 1)).z;
    let div = 0.5 / h * ((vxR - vxL) + (vyU - vyD) + (vzF - vzB));
    textureStore(divOut, gid, vec4<f32>(div, 0.0, 0.0, 0.0));
}
