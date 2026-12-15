// Raymarched volumetrics: front-to-back transmission through the smoke/
// fuel/temperature fields, blackbody-style fire ramp, noise-eroded smoke lit
// by flame glow + a Params-driven directional light, studio floor, bounds helper.
//
// Bindings: 0 uniform | 1 fields | 2 noise | 3 clamp sampler | 4 repeat sampler
//           5 colored-smoke tint (issue #25; only sampled when misc.w = 1)

struct RenderU {
    camPos: vec4<f32>,     // xyz eye, w tan(fov/2)
    camFwd: vec4<f32>,     // xyz forward, w 1/aspect
    camRight: vec4<f32>,   // xyz right, w domain size
    camUp: vec4<f32>,      // xyz up, w sim time (s)
    viewport: vec4<f32>,   // w, h, frame index, smoke self-shadow amount
    fireA: vec4<f32>,      // flame intensity, flame bias, flame threshold, palette
    fireB: vec4<f32>,      // smoke density, smoke flame-light, ambient, sun
    smokeCol: vec4<f32>,   // smoke rgb, detail erosion
    detailBg: vec4<f32>,   // detail scale, exposure, showFloor, showBounds
    bgColor: vec4<f32>,    // background rgb, raymarch steps
    misc: vec4<f32>,       // ortho flag, ortho half-height at target, transparent flag, -
    custom0: vec4<f32>,    // custom flame ramp stop 0 (coolest), rgb
    custom1: vec4<f32>,
    custom2: vec4<f32>,
    custom3: vec4<f32>,
    custom4: vec4<f32>,    // custom flame ramp stop 4 (hottest), rgb
    sunDir: vec4<f32>,     // xyz direction TO the sun (host-normalized), w unused
    pointMeta: vec4<f32>,  // x: active point-light count, yzw spare
    // 4 point lights x 2 rows: [pos.xyz, intensity] [color.rgb, range]
    pointLights: array<vec4<f32>, 8>,
    // Issue #16/#17 (trailing append): x pass id (0 beauty, 1 depth,
    // 2 smoke mask, 3 flame mask, 4 emissive, 5 temperature),
    // y pack mode, z linear HDR (pre-tonemap, EXR), w spare.
    passCfg: vec4<f32>,
    // Packed channel sources r/g/b/a (0 off, 1 depth, 2 smoke mask,
    // 3 flame mask, 4 temperature, 5 alpha coverage).
    packCh: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: RenderU;
@group(0) @binding(1) var fieldsTex: texture_3d<f32>;
@group(0) @binding(2) var noiseTex: texture_3d<f32>;
@group(0) @binding(3) var clampSamp: sampler;
@group(0) @binding(4) var repeatSamp: sampler;
@group(0) @binding(5) var colTex: texture_3d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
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
    return out;
}

fn hash2(p: vec2<f32>, seed: f32) -> f32 {
    // PCG-style integer hash: fully decorrelated per pixel (the previous
    // sin-based hash left neighbouring pixels correlated, which kept
    // march-step planes coherent and showed up as contour-ring banding
    // on a static camera).
    var h = u32(p.x) * 1973u + u32(p.y) * 9277u + u32(seed * 26699.0) * 26699u;
    h ^= h >> 16;
    h *= 0x21f0aaadu;
    h ^= h >> 15;
    h *= 0x735a2d97u;
    h ^= h >> 15;
    return f32(h) / 4294967296.0;
}

// 2-octave detail noise from the tileable noise texture (different channels;
// each channel is already a 4-octave sum, so one tap less than before is
// visually near-identical but ~33% cheaper on occupied steps).
fn detailNoise(uvw: vec3<f32>, scale: f32, t: f32) -> f32 {
    let flow = vec3<f32>(0.0, -t * 0.035, 0.0);
    let q = uvw * scale + flow;
    let a = textureSampleLevel(noiseTex, repeatSamp, q, 0.0).x;
    let b = textureSampleLevel(noiseTex, repeatSamp, q * 2.03 + vec3<f32>(0.37, 0.11, 0.53), 0.0).y;
    return clamp(a * 0.65 + b * 0.35, 0.0, 1.0);
}

fn rampStops(t: f32, c0: vec3<f32>, c1: vec3<f32>, c2: vec3<f32>, c3: vec3<f32>, c4: vec3<f32>) -> vec3<f32> {
    var col = c0;
    col = mix(col, c1, smoothstep(0.12, 0.38, t));
    col = mix(col, c2, smoothstep(0.38, 0.62, t));
    col = mix(col, c3, smoothstep(0.62, 0.84, t));
    col = mix(col, c4, smoothstep(0.84, 1.0, t));
    return col;
}

fn fireColor(tIn: f32, palette: f32) -> vec3<f32> {
    let t = clamp(tIn, 0.0, 1.0);
    if (palette < 0.5) {
        // Inferno: deep red -> orange -> yellow-white.
        return rampStops(t,
            vec3<f32>(0.05, 0.0, 0.0),
            vec3<f32>(0.55, 0.04, 0.0),
            vec3<f32>(1.15, 0.30, 0.02),
            vec3<f32>(1.30, 0.55, 0.08),
            vec3<f32>(1.35, 0.85, 0.35));
    } else if (palette < 1.5) {
        // Ember: smouldering reds, faint hot tips.
        return rampStops(t,
            vec3<f32>(0.03, 0.0, 0.0),
            vec3<f32>(0.38, 0.03, 0.0),
            vec3<f32>(0.85, 0.16, 0.02),
            vec3<f32>(1.05, 0.38, 0.08),
            vec3<f32>(1.15, 0.68, 0.30));
    } else if (palette < 2.5) {
        // Blue gas: deep blue -> electric blue -> cyan-white.
        return rampStops(t,
            vec3<f32>(0.0, 0.0, 0.06),
            vec3<f32>(0.02, 0.10, 0.75),
            vec3<f32>(0.08, 0.45, 1.25),
            vec3<f32>(0.35, 0.80, 1.35),
            vec3<f32>(0.85, 1.05, 1.30));
    } else if (palette < 3.5) {
        // Toxic / chemical green.
        return rampStops(t,
            vec3<f32>(0.0, 0.04, 0.0),
            vec3<f32>(0.05, 0.45, 0.05),
            vec3<f32>(0.25, 1.05, 0.18),
            vec3<f32>(0.62, 1.25, 0.35),
            vec3<f32>(1.05, 1.30, 0.70));
    }
    // Custom user ramp (5 colour-picker stops).
    return rampStops(t, u.custom0.rgb, u.custom1.rgb, u.custom2.rgb, u.custom3.rgb, u.custom4.rgb);
}

fn hgPhase(cosT: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * cosT, 1e-4), 1.5) * 0.25;
}

fn backgroundColor(ro: vec3<f32>, rd: vec3<f32>) -> vec3<f32> {
    let bg = u.bgColor.rgb;
    let top = bg * 2.4 + vec3<f32>(0.004, 0.008, 0.018);
    var col = mix(bg * 0.55, top, smoothstep(-0.35, 0.75, rd.y));
    // Camera below horizon: floor shading.
    if (u.detailBg.z > 0.5 && rd.y < -1e-4) {
        let tFloor = -ro.y / rd.y;
        if (tFloor > 0.0) {
            let fp = ro + rd * tFloor;
            let fade = exp(-length(fp.xz - vec2<f32>(u.camRight.w * 0.5)) * 0.045);
            // Soft studio grid with fwidth anti-aliasing.
            let guv = fp.xz * 0.5;
            let gd = abs(fract(guv - 0.5) - 0.5) / max(fwidth(guv), vec2<f32>(1e-4));
            let gridLine = 1.0 - min(min(gd.x, gd.y), 1.0);
            let floorCol = vec3<f32>(0.028, 0.032, 0.040) + vec3<f32>(0.05, 0.055, 0.065) * gridLine + u.bgColor.rgb * 0.15;
            // Soft contact shadow under the domain footprint (sdf falloff).
            let half = u.camRight.w * 0.5;
            let q2 = abs(fp.xz - vec2<f32>(half)) - vec2<f32>(half);
            let sdf = length(max(q2, vec2<f32>(0.0))) + min(max(q2.x, q2.y), 0.0);
            let contact = 1.0 - smoothstep(0.0, 1.6, sdf);
            col = mix(col, floorCol * fade + col * (1.0 - fade), 0.92);
            col *= (1.0 - contact * 0.28 * fade);
        }
    }
    return col;
}

fn boxIntersect(ro: vec3<f32>, rd: vec3<f32>, domain: f32) -> vec2<f32> {
    let bMin = vec3<f32>(0.0);
    let bMax = vec3<f32>(domain);
    let inv = 1.0 / rd;
    let t0s = (bMin - ro) * inv;
    let t1s = (bMax - ro) * inv;
    let tSmaller = min(t0s, t1s);
    let tBigger = max(t0s, t1s);
    let tNear = max(max(tSmaller.x, tSmaller.y), tSmaller.z);
    let tFar = min(min(tBigger.x, tBigger.y), tBigger.z);
    return vec2<f32>(tNear, tFar);
}

fn edgeGlow(uvw: vec3<f32>) -> f32 {
    // Distance (in uvw space) to the nearest domain edge, from a point on a face.
    let d = min(min(uvw.x, 1.0 - uvw.x), min(min(uvw.y, 1.0 - uvw.y), min(uvw.z, 1.0 - uvw.z)));
    // Second-smallest distance => proximity to an edge/corner line.
    let sorted = sort3(uvw);
    _ = d;
    return 1.0 - smoothstep(0.0, 0.012, sorted.y);
}
fn sort3(v: vec3<f32>) -> vec3<f32> {
    var a = min(min(v.x, 1.0 - v.x), min(v.y, 1.0 - v.y));
    a = min(a, 1.0 - v.z);
    var b = max(max(uvwDist(v.x), uvwDist(v.y)), uvwDist(v.z));
    // sorted.y equivalent: middle of the three axis distances
    let dx = uvwDist(v.x); let dy = uvwDist(v.y); let dz = uvwDist(v.z);
    let mn = min(dx, min(dy, dz));
    let mx = max(dx, max(dy, dz));
    let mid = dx + dy + dz - mn - mx;
    _ = a; _ = b;
    return vec3<f32>(mn, mid, mx);
}
fn uvwDist(x: f32) -> f32 { return min(x, 1.0 - x); }

// Packed-channel source pick (issue #16 phase 2). Scalar values only;
// emissive is a standalone pass, not a pack source.
fn pickChannel(id: f32, depth: f32, smoke: f32, flame: f32, temp: f32, alpha: f32) -> f32 {
    let i = u32(id + 0.5);
    if (i == 1u) { return depth; }
    if (i == 2u) { return smoke; }
    if (i == 3u) { return flame; }
    if (i == 4u) { return temp; }
    if (i == 5u) { return alpha; }
    return 0.0;
}

@fragment
fn fs_main(@builtin(position) fragPos: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.viewport.xy;
    // Framebuffer y grows downwards; flip to get NDC y-up for the camera basis.
    let ndc = vec2<f32>((fragPos.x / res.x) * 2.0 - 1.0, 1.0 - (fragPos.y / res.y) * 2.0);
    let tanHalf = u.camPos.w;
    var rd = normalize(u.camFwd.xyz
        + u.camRight.xyz * ndc.x * tanHalf / u.camFwd.w
        + u.camUp.xyz * ndc.y * tanHalf);
    var ro = u.camPos.xyz;
    if (u.misc.x > 0.5) {
        // Orthographic (Blender numpad 5): parallel rays through a window
        // sized like the perspective frustum at the target distance.
        let halfH = u.misc.y;
        let halfW = halfH / u.camFwd.w;
        ro = ro + u.camRight.xyz * (ndc.x * halfW) + u.camUp.xyz * (ndc.y * halfH);
        rd = u.camFwd.xyz;
    }
    let domain = u.camRight.w;
    let time = u.camUp.w;

    var col = vec3<f32>(0.0);
    var trans = 1.0;
    // Pass accumulators (issue #16). Only fed when a non-beauty pass
    // or packing is selected, so the beauty path is bit-identical.
    let wantPass = u.passCfg.x > 0.5 || u.passCfg.y > 0.5;
    var wSum = 0.0;
    var wDist = 0.0;
    var wTemp = 0.0;
    var tauSmoke = 0.0;
    var tauFlame = 0.0;
    var flameCol = vec3<f32>(0.0);

    let hit = boxIntersect(ro, rd, domain);
    var tNear = max(hit.x, 0.0);
    let tFar = hit.y;
    let steps = i32(u.bgColor.w + 0.5);
    if (tFar > tNear && steps > 0) {
        let segLen = (tFar - tNear) / f32(steps);
        // Jittered march start kills banding.
        let jit = hash2(fragPos.xy, u.viewport.z + u.viewport.w * 7.0);
        var t = tNear + segLen * jit;
        let sunDir = u.sunDir.xyz; // host-normalized in engine.rs (see pack site)
        let sunPhase = hgPhase(dot(rd, sunDir), 0.35);
        let smokeCol = u.smokeCol.rgb;
        let detail = u.smokeCol.w;
        let detailScale = u.detailBg.x;

        for (var i = 0; i < steps; i++) {
            if (trans < 0.02) { break; }
            // Midpoint sampling: integrate each segment at its centre
            // (with the jittered phase) — less step-plane banding than
            // sampling at segment starts.
            let p = ro + rd * (t + segLen * 0.5);
            let uvw = p / domain;
            let f = textureSampleLevel(fieldsTex, clampSamp, uvw, 0.0);
            let smokeF = f.x;
            let fuelF = f.y;
            let tempF = f.z;
            if (smokeF > 0.002 || fuelF > 0.002) {
                // detail==0 needs no noise taps at all (neutral erosion).
                let n = select(0.5, detailNoise(uvw, detailScale, time), detail > 0.001);
                // Eroded smoke density.  Soft edge (smoothstep) instead of a
                // hard max(): the hard clamp creates a density iso-surface
                // that the marcher renders as contour rings on a static camera.
                let erode = detail * (1.0 - n) * (0.10 + 0.35 * clamp(smokeF, 0.0, 1.0));
                let sBody = max(smokeF - erode, 0.0);
                let dSmoke = sBody * smoothstep(0.0, 0.25, sBody);
                // Flame: fuel shaped by heat and noise (soft-edged, as above).
                let heat = clamp(tempF * 1.35, 0.0, 1.0);
                var dFlame = fuelF * heat;
                let fBody = max(dFlame - u.fireA.z * (0.35 + 0.65 * (1.0 - n)) * 1.6, 0.0);
                dFlame = fBody * smoothstep(0.0, 0.18, fBody) * 1.6;

                let sigma = dSmoke * u.fireB.x * 1.7 + dFlame * 2.6;
                if (sigma > 0.001) {
                    // Colour by heat *and* remaining fuel: white-hot core at
                    // the base cooling to deep red at the fuel-starved tip.
                    let heatT = clamp((tempF * 0.40 + u.fireA.y * 1.5) * clamp(fuelF * 1.3, 0.0, 1.0), 0.0, 1.0);
                    let fc = fireColor(heatT, u.fireA.w);
                    // Flame self-emission.
                    var emission = fc * dFlame * u.fireA.x * 1.15;
                    // Smoke lit by ambient + sun (light-marched self-shadow)
                    // + nearby flame glow.
                    var sunTerm = u.fireB.w * sunPhase * 1.6;
                    let shadowAmt = u.viewport.w;
                    if (shadowAmt > 0.01 && dSmoke > 0.02) {
                        // 3 taps at 0.44 spacing: same optical-depth integral
                        // (3*0.44 = 6*0.22) at half the texture fetches.
                        var sh = 0.0;
                        var sp = p + sunDir * 0.18;
                        for (var j = 0; j < 3; j++) {
                            if (any(sp < vec3<f32>(0.0)) || any(sp > vec3<f32>(domain))) { break; }
                            let sf = textureSampleLevel(fieldsTex, clampSamp, sp / domain, 0.0);
                            sh += max(sf.x - 0.05, 0.0) * 0.44;
                            sp += sunDir * 0.44;
                        }
                        sunTerm *= mix(1.0, exp(-sh * 3.0), shadowAmt);
                    }
                    // Point lights (issue #15 phase 2): smoke-only, no
                    // shadow march in v1 (documented light leak);
                    // windowed (1-d/range)^2 attenuation, sun-scale
                    // phase term. Count 0 => loop breaks immediately.
                    var pointTerm = vec3<f32>(0.0);
                    if (u.pointMeta.x > 0.5 && dSmoke > 0.02) {
                        let pCount = u32(u.pointMeta.x + 0.5);
                        for (var li = 0u; li < 4u; li++) {
                            if (li >= pCount) { break; }
                            let la = u.pointLights[li * 2u];
                            let lb = u.pointLights[li * 2u + 1u];
                            let toL = la.xyz - p;
                            let d = length(toL);
                            if (d >= lb.w || d < 1e-4) { continue; }
                            let wx = 1.0 - d / lb.w;
                            let att = wx * wx;
                            let ph = hgPhase(dot(rd, toL / d), 0.35);
                            pointTerm += lb.rgb * (la.w * att * ph * 1.6);
                        }
                    }
                    // Colored smoke (issue #25): per-emitter tint field
                    // multiplies the smoke albedo only; the flame-glow
                    // term stays untinted. The branch keeps the legacy
                    // operand exact when the feature is off (misc.w = 0).
                    var albedo = smokeCol;
                    if (u.misc.w > 0.5) {
                        let tint = textureSampleLevel(colTex, clampSamp, uvw, 0.0).xyz;
                        albedo = smokeCol * clamp(tint, vec3<f32>(0.0), vec3<f32>(2.0));
                    }
                    let lit = albedo * (u.fireB.z + sunTerm) + albedo * pointTerm
                        + fc * (u.fireB.y * clamp(tempF, 0.0, 1.0) * 0.85);
                    emission += lit * dSmoke * 1.05;
                    col += trans * emission * segLen * exp(-sigma * segLen * 0.5);
                    if (wantPass) {
                        // Absorbed-fraction weight at this segment,
                        // per-channel optical depths (sigma split as
                        // composed above), weighted distance/temp, and
                        // the flame-only radiance (emissive pass).
                        let wgt = trans * (1.0 - exp(-sigma * segLen));
                        wSum += wgt;
                        wDist += wgt * (t + segLen * 0.5);
                        wTemp += wgt * tempF;
                        tauSmoke += dSmoke * u.fireB.x * 1.7 * segLen;
                        tauFlame += dFlame * 2.6 * segLen;
                        let flameEmission = fc * dFlame * u.fireA.x * 1.15;
                        flameCol += trans * flameEmission * segLen * exp(-sigma * segLen * 0.5);
                    }
                    trans *= exp(-sigma * segLen);
                }
            }
            t += segLen;
        }
    }

    // Transparent mode: no background/floor — colour is the volume
    // emission only, alpha (below) is the coverage 1-transmittance.
    let transparent = u.misc.z > 0.5;
    var out = vec3<f32>(0.0);
    if (!transparent) {
        // Opaque pixels (trans~0) gain <1% from the background term;
        // skip its floor/grid evaluation there.
        out = select(col, col + trans * backgroundColor(ro, rd), trans > 0.01);
    } else {
        out = col;
    }

    // Bounds helper: brighten pixels whose ray enters/exits near an edge.
    // Skipped in linear HDR mode (EXR carries no editor overlay).
    if (u.detailBg.w > 0.5 && tFar > 0.0 && !transparent && u.passCfg.z < 0.5) {
        let eIn = clamp((ro + rd * max(hit.x, 0.0)) / domain, vec3<f32>(0.0), vec3<f32>(1.0));
        let eOut = clamp((ro + rd * tFar) / domain, vec3<f32>(0.0), vec3<f32>(1.0));
        let g = max(edgeGlow(eIn), edgeGlow(eOut));
        out += vec3<f32>(0.10, 0.35, 0.55) * g * 0.7 * trans;
    }

    // Render passes & channel packing (issue #16). Beauty (passCfg.x
    // = 0, pack off) falls through to the legacy exposure/ACES path
    // below untouched. Scalar passes/packed channels are raw 0..1
    // values (no exposure/tonemap), alpha = 1 except a packed alpha
    // channel, which carries coverage. Depth is the absorbed-fraction
    // weighted mean distance along the ray, normalised by the domain
    // intersection segment (0 at the entry face, 1 at exit; 0 where
    // the ray absorbs nothing). Masks saturate where the marcher's
    // early exit (trans < 0.02) truncates the optical-depth sums.
    {
        let segRange = max(tFar - tNear, 1e-4);
        let depthVal = select(0.0, clamp((wDist / wSum - tNear) / segRange, 0.0, 1.0), wSum > 1e-6);
        let tempVal = select(0.0, clamp((wTemp / wSum) * 0.5, 0.0, 1.0), wSum > 1e-6);
        let smokeVal = 1.0 - exp(-tauSmoke);
        let flameVal = 1.0 - exp(-tauFlame);
        let alphaVal = clamp(1.0 - trans, 0.0, 1.0);
        if (u.passCfg.y > 0.5) {
            let aOut = select(1.0, pickChannel(u.packCh.w, depthVal, smokeVal, flameVal, tempVal, alphaVal), u32(u.packCh.w + 0.5) != 0u);
            return vec4<f32>(
                pickChannel(u.packCh.x, depthVal, smokeVal, flameVal, tempVal, alphaVal),
                pickChannel(u.packCh.y, depthVal, smokeVal, flameVal, tempVal, alphaVal),
                pickChannel(u.packCh.z, depthVal, smokeVal, flameVal, tempVal, alphaVal),
                aOut,
            );
        }
        let passId = u32(u.passCfg.x + 0.5);
        if (passId == 1u) { return vec4<f32>(depthVal); }
        if (passId == 2u) { return vec4<f32>(smokeVal); }
        if (passId == 3u) { return vec4<f32>(flameVal); }
        if (passId == 5u) { return vec4<f32>(tempVal); }
        if (passId == 4u) {
            // Emissive: flame-only radiance, beauty exposure + ACES,
            // no background/floor/bounds. Alpha = 1 (opaque pass).
            // Linear HDR (EXR) skips the ACES.
            if (u.passCfg.z > 0.5) { return vec4<f32>(flameCol * u.detailBg.y, 1.0); }
            var eo = flameCol * u.detailBg.y;
            let a = 2.51;
            let b = 0.03;
            let c = 2.43;
            let d = 0.59;
            let e = 0.14;
            eo = clamp((eo * (a * eo + b)) / (eo * (c * eo + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
            return vec4<f32>(eo, 1.0);
        }
    }

    // Linear HDR (issue #17 EXR): exposure only — no vignette, no
    // ACES, no bounds helper. Background/floor remain (linear);
    // alpha is coverage when transparent, else 1. Packed/scalar
    // passes already returned above with their raw values.
    if (u.passCfg.z > 0.5) {
        let la = select(1.0, clamp(1.0 - trans, 0.0, 1.0), transparent);
        return vec4<f32>(out * u.detailBg.y, la);
    }

    // Exposure + ACES-ish filmic tonemap + gentle vignette (SKIPPED when
    // transparent so exported flame colour/alpha composite cleanly).
    out *= u.detailBg.y;
    if (!transparent) {
        let uv = fragPos.xy / res;
        let vig = 1.0 - 0.28 * pow(length(uv - vec2<f32>(0.5)) * 1.35, 2.2);
        out *= max(vig, 0.55);
    }
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    out = clamp((out * (a * out + b)) / (out * (c * out + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
    let alpha = select(1.0, clamp(1.0 - trans, 0.0, 1.0), transparent);
    return vec4<f32>(out, alpha);
}
