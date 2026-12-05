// Shows the element more the further down it is, and all of it once the page has scrolled.
// The artist page lays blurred copies of the picture over the sharp one with this, so the
// picture blurs progressively. One texture read per pixel.
//
// Params:
//   0  where the element starts to show, as a fraction of its height
//   1  where it shows in full
//   2  0..1, how far the page has scrolled: at 1 all of it shows

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let color = textureSampleLevel(t_src, s_src, rune_src_uv(in.uv), 0.0);
    let down = smoothstep(rune_param(0u), rune_param(1u), in.uv.y);
    return color * mix(down, 1.0, clamp(rune_param(2u), 0.0, 1.0));
}
