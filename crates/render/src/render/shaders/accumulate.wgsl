// FHS: Progressive anti-aliasing of the 3D viewport (spec `3D-9`). While nothing changes, the
// colour pass is rendered again and again with a sub-pixel shift of the camera and another
// dither of the hair coverage; these pictures are averaged here.
//
// One shader for two fullscreen passes that both copy a texture pixel by pixel:
//   accumulate  the picture of one sample (sRGB target, read as linear) into the sum; the
//               pipeline blends with a constant factor 1 / n, which makes the target the
//               running mean of n pictures
//   present     the mean into the output texture (the hardware encodes sRGB)
// Colours are premultiplied and linear in both, so the mean of the pictures is the picture
// of the mean coverage.

@group(0) @binding(0) var source: texture_2d<f32>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
};

// One triangle that covers the whole viewport.
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VsOut {
    var out: VsOut;
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    out.clip = vec4<f32>(x, y, 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureLoad(source, vec2<i32>(in.clip.xy), 0);
}
