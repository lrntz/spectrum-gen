// One Jacobi iteration for the pressure Poisson equation  lap(p) = div.
// Boundary: clamped (zero-gradient / Neumann) neighbours.

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    let h = cell();
    let pL = loadPressC(id - vec3<i32>(1, 0, 0)).x;
    let pR = loadPressC(id + vec3<i32>(1, 0, 0)).x;
    let pD = loadPressC(id - vec3<i32>(0, 1, 0)).x;
    let pU = loadPressC(id + vec3<i32>(0, 1, 0)).x;
    let pB = loadPressC(id - vec3<i32>(0, 0, 1)).x;
    let pF = loadPressC(id + vec3<i32>(0, 0, 1)).x;
    let div = textureLoad(divIn, gid, 0).x;
    let p = (pL + pR + pD + pU + pB + pF - div * h * h) / 6.0;
    textureStore(pressOut, gid, vec4<f32>(p, 0.0, 0.0, 0.0));
}
