// Zeroes the ping-pong output slots (used to reset the simulation).

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    textureStore(velOut, gid, vec4<f32>(0.0));
    textureStore(scalOut, gid, vec4<f32>(0.0));
    textureStore(pressOut, gid, vec4<f32>(0.0));
    textureStore(divOut, gid, vec4<f32>(0.0));
}
