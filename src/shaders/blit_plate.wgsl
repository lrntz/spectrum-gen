// Viewport blit with a backplate reference image composited UNDER
// the transparent volume (issue #19 phase 3).
// Bindings: 0 uniform (plate aspect, target aspect) | 1 volume src |
// 2 plate texture | 3 sampler (clamp-to-edge: letterbox areas extend
// the plate edges, matching the CPU composite in main.rs).

struct U {
    aspect: vec4<f32>, // x: plate w/h, y: target rect w/h, zw unused
}

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var plateTex: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(p[vi], 0.0, 1.0);
    out.uv = p[vi] * 0.5 + vec2<f32>(0.5);
    out.uv.y = 1.0 - out.uv.y;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let vol = textureSample(src, samp, in.uv);
    // Letterbox-contain the plate in the viewport rect (centred).
    var suv = in.uv;
    if (u.aspect.y > u.aspect.x) {
        // Target wider than plate: fit by height, pillarbox sides.
        let wf = u.aspect.x / u.aspect.y;
        suv.x = (in.uv.x - (1.0 - wf) * 0.5) / wf;
    } else {
        // Target taller: fit by width, letterbox top/bottom.
        let hf = u.aspect.y / u.aspect.x;
        suv.y = (in.uv.y - (1.0 - hf) * 0.5) / hf;
    }
    let plate = textureSample(plateTex, samp, clamp(suv, vec2<f32>(0.0), vec2<f32>(1.0)));
    // Volume colour is premultiplied (front-to-back emission), so a
    // straight "over" composite is vol + plate * transmittance.
    let rgb = vol.rgb + plate.rgb * (1.0 - vol.a);
    return vec4<f32>(rgb, 1.0);
}
