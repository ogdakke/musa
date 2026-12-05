// Progressive blur, after voidmesh's wlur: a Gaussian whose sigma follows a curve down the
// element. Two elements nest, each running this shader over the one inside it: the inner blurs
// across, the outer blurs down and then decides how much of the result shows over the sharp
// picture under it.
//
// Params:
//   0  axis: 0 blurs across, 1 blurs down and composites
//   1  the largest sigma, in points
//   2  where the blur starts, as a fraction of the height
//   3  how far the ramp runs, as a fraction of the height
//   4  0..1, how far the page has scrolled: at 1 the whole picture is at the largest sigma

const TAPS: i32 = 24;

fn blur_factor(uv: vec2<f32>) -> f32 {
    let ramp = clamp((uv.y - rune_param(2u)) / max(rune_param(3u), 0.0001), 0.0, 1.0);
    // Ease in: the blur gathers slowly, as the eye expects of depth of field.
    let eased = ramp * ramp * (3.0 - 2.0 * ramp);
    return mix(eased * eased, 1.0, clamp(rune_param(4u), 0.0, 1.0));
}

fn tap(uv: vec2<f32>) -> vec4<f32> {
    // Clamped, so the edge repeats and nothing dark bleeds in from outside.
    return textureSampleLevel(t_src, s_src, rune_src_uv(clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0))), 0.0);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let down = rune_param(0u) > 0.5;
    let factor = blur_factor(in.uv);
    let sigma = factor * rune_param(1u) * u_rune.scale;
    var color = tap(in.uv);
    if (sigma > 0.5) {
        // The taps always span 2.5 sigma, so a small sigma samples finely and a large one
        // stays inside the same cost.
        let stride = sigma * 2.5 / f32(TAPS);
        let step = select(vec2<f32>(stride, 0.0), vec2<f32>(0.0, stride), down) / max(u_rune.pixel_size, vec2<f32>(1.0));
        var total = 1.0;
        for (var i: i32 = 1; i <= TAPS; i = i + 1) {
            let o = f32(i) * stride;
            let w = exp(-(o * o) / (2.0 * sigma * sigma));
            color = color + (tap(in.uv + step * f32(i)) + tap(in.uv - step * f32(i))) * w;
            total = total + 2.0 * w;
        }
        color = color / total;
    }
    if (!down) {
        return color;
    }
    // Composite: nothing where the picture is still sharp, all of the blur once it has begun.
    return color * smoothstep(0.0, 0.12, factor);
}
