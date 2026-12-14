// Seamless-loop crossfade (issue #11).
//
// Linearly blends the current velocity/scalar fields towards the
// loop-start snapshot. `t = 0` keeps the current fields, `t = 1`
// reproduces the snapshot exactly (textureLoad, not filtering).
// The host writes the result into the *other* ping-pong slots and
// flips the current indices, so the sim continues from the blended
// state on the next step.

struct BlendU {
    // grid x, y, z, spare
    grid: vec4<u32>,
    // t, spare...
    misc: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: BlendU;
@group(0) @binding(1) var velA: texture_3d<f32>;
@group(0) @binding(2) var scalA: texture_3d<f32>;
@group(0) @binding(3) var velB: texture_3d<f32>;
@group(0) @binding(4) var scalB: texture_3d<f32>;
@group(0) @binding(5) var velOut: texture_storage_3d<rgba16float, write>;
@group(0) @binding(6) var scalOut: texture_storage_3d<rgba16float, write>;

@compute @workgroup_size(16, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid >= u.grid.xyz)) {
        return;
    }
    let t = clamp(u.misc.x, 0.0, 1.0);
    let a = textureLoad(velA, gid, 0);
    let b = textureLoad(velB, gid, 0);
    let sa = textureLoad(scalA, gid, 0);
    let sb = textureLoad(scalB, gid, 0);
    textureStore(velOut, gid, mix(a, b, t));
    textureStore(scalOut, gid, mix(sa, sb, t));
}
