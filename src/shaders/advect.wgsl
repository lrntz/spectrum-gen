// Semi-Lagrangian advection (backtrace + trilinear sample).
//  advectVel:    velocity advects itself.
//  advectScalars: smoke/fuel/temperature advect with `velIn` (the *new*
//                 velocity), then burn coupling + decay are applied.

@compute @workgroup_size(16, 4, 4)
fn advectVel(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    let velC = loadVel(gid).xyz;
    let back = wp - velC * dt();
    let v = sampleVel(back).xyz;
    // Colliders (issue #10): the backtraced sample can pull velocity
    // from inside a solid; re-apply enforcement on the output (this
    // is the last velocity write before sources injects).
    let v2 = applyColliders(wp, v);
    textureStore(velOut, gid, vec4<f32>(v2, 0.0));
}

@compute @workgroup_size(16, 4, 4)
fn advectScalars(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (!inGrid(gid)) { return; }
    let wp = worldCenter(gid);
    // Centre velocity: worldCenter is exactly a texel centre, so an
    // unfiltered load returns the identical value as the trilinear tap.
    let velC = loadVel(gid).xyz;
    let back = wp - velC * dt();
    var s = sampleScal(back);
    let dti = dt();

    var smoke = s.x;
    var fuel = s.y;
    var temp = s.z;

    // Combustion: fuel burns in proportion to temperature, releasing
    // heat and producing smoke.
    let burnAmt = u.burn.x * dti * fuel * clamp(temp, 0.0, 1.0);
    fuel = max(fuel - burnAmt, 0.0);
    temp += u.burn.y * burnAmt;
    smoke += u.burn.z * burnAmt;

    // Decay / cooling (exponential).
    smoke *= exp(-u.decay.x * dti);
    // Fuel dissipation is amplified x3 so this control can compete with
    // burn consumption (~1/s where hot), which otherwise masks it.
    fuel *= exp(-u.decay.y * 3.0 * dti);
    temp *= exp(-u.decay.z * dti);

    smoke = max(smoke, 0.0);
    temp = clamp(temp, 0.0, 2.0);
    // Colliders (issue #10): solids hold no scalars — without this a
    // toggled-on collider would render as a frozen ghost volume (only
    // ~0.13/s dissipation) and emitter overlap would refill it.
    if (insideCollider(wp)) {
        smoke = 0.0;
        fuel = 0.0;
        temp = 0.0;
    }
    textureStore(scalOut, gid, vec4<f32>(smoke, fuel, temp, 0.0));
}
