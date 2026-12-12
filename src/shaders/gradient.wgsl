// Pressure projection: velocity -= grad(p).

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let id = vec3<i32>(gid);
    let h = cell();
    let gx = (loadPressC(id + vec3<i32>(1, 0, 0)).x - loadPressC(id - vec3<i32>(1, 0, 0)).x) / (2.0 * h);
    let gy = (loadPressC(id + vec3<i32>(0, 1, 0)).x - loadPressC(id - vec3<i32>(0, 1, 0)).x) / (2.0 * h);
    let gz = (loadPressC(id + vec3<i32>(0, 0, 1)).x - loadPressC(id - vec3<i32>(0, 0, 1)).x) / (2.0 * h);
    let vel = loadVel(gid).xyz - vec3<f32>(gx, gy, gz);
    textureStore(velOut, gid, vec4<f32>(vel, 0.0));
}
