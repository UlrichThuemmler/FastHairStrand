// Full-screen passes that build the hair maps of the 3D viewport (`live_maps.rs`, `mips.rs`).
//
// The source of a pack pass is a document texture of the strand renderer: 8 bit, rgb = value
// times coverage, alpha = coverage, colour values sRGB-encoded. The packed maps keep that
// premultiplied form, because premultiplied values can be filtered linearly (mips, bilinear,
// anisotropic) and the shader gets the hair value back by dividing by the coverage.
//
//   fs_pack_color   albedo: sRGB-encoded -> linear, into an sRGB target (the hardware encodes)
//   fs_pack_value   one data channel: the pipeline masks the component it belongs in
//   fs_pack_flow    direction: red and green, the coverage in alpha
//   fs_downsample   next mip level: box filter over the footprint of the target texel

@group(0) @binding(0) var source: texture_2d<f32>;

@vertex
fn vs_fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the whole target.
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

@fragment
fn fs_pack_color(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(source, vec2<i32>(floor(frag.xy)), 0);
    var result = vec4<f32>(0.0);
    if (texel.a > 0.0) {
        // The transfer curve applies to the colour, not to "colour times coverage".
        let encoded = clamp(texel.rgb / texel.a, vec3<f32>(0.0), vec3<f32>(1.0));
        result = vec4<f32>(srgb_to_linear(encoded) * texel.a, texel.a);
    }
    return result;
}

@fragment
fn fs_pack_value(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(source, vec2<i32>(floor(frag.xy)), 0);
    // Grey channels carry the same number in r, g and b.
    return vec4<f32>(texel.r);
}

@fragment
fn fs_pack_flow(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(source, vec2<i32>(floor(frag.xy)), 0);
    return vec4<f32>(texel.r, texel.g, 0.0, texel.a);
}

// Must stay the same filter as `mips::downsample` (the tests compare the two): the target
// texel covers the source interval [p, p + 1) * ratio on each axis, every source texel counts
// with the part of it that lies inside. For even sizes that is the plain 2 x 2 average; for
// odd sizes no row or column is dropped.
@fragment
fn fs_downsample(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let src_size = vec2<i32>(textureDimensions(source));
    let dst_size = max(src_size / 2, vec2<i32>(1));
    let ratio = vec2<f32>(src_size) / vec2<f32>(dst_size);
    let start = floor(frag.xy) * ratio;
    let end = start + ratio;
    let first = vec2<i32>(floor(start));
    var sum = vec4<f32>(0.0);
    for (var j = 0; j < 4; j++) {
        let ty = first.y + j;
        let wy = max(min(end.y, f32(ty) + 1.0) - max(start.y, f32(ty)), 0.0);
        for (var i = 0; i < 4; i++) {
            let tx = first.x + i;
            let wx = max(min(end.x, f32(tx) + 1.0) - max(start.x, f32(tx)), 0.0);
            let at = clamp(vec2<i32>(tx, ty), vec2<i32>(0), src_size - vec2<i32>(1));
            sum += textureLoad(source, at, 0) * (wx * wy);
        }
    }
    return sum / (ratio.x * ratio.y);
}
