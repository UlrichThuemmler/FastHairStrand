// Full-screen passes behind the strand pass (`strand.wgsl`).
//
// All images here hold "value times coverage" in rgb and the coverage in alpha
// (premultiplied), in a float format.
//
//   fs_reduce   supersampling: averages n x n texels into one (box filter)
//   fs_ao       ambient occlusion from the depth image
//   fs_present  final image for display: card background under the hair, 8 bit

struct Post {
    // present: rgb = background colour of the channel inside cards, w = 1 if there is one
    background: vec4<f32>,
    // ao: x = radius in pixels, y = depth range that fully occludes, z = strength,
    //     w = darkest value
    ao: vec4<f32>,
    // reduce: x = supersampling factor
    modes: vec4<u32>,
};

@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var card_mask: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;

@vertex
fn vs_fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the whole target.
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_reduce(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let n = i32(max(post.modes.x, 1u));
    let base = vec2<i32>(floor(frag.xy)) * n;
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < n; y++) {
        for (var x = 0; x < n; x++) {
            sum += textureLoad(source, base + vec2<i32>(x, y), 0);
        }
    }
    return sum / f32(n * n);
}

const AO_TAPS: i32 = 48;
// Golden angle: consecutive taps of the spiral never line up.
const GOLDEN_ANGLE: f32 = 2.39996323;

// Ambient occlusion of a height field. `source` is the depth channel: the layer of the hair
// visible in each pixel (larger = closer to the viewer). A hair is occluded by the hair
// around it that lies higher; hair below it and empty space let the light in. Sampled on a
// fixed spiral, so the result has no noise and is the same in the viewport and in the bake.
@fragment
fn fs_ao(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(source));
    let here = textureLoad(source, vec2<i32>(floor(frag.xy)), 0);
    var result = vec4<f32>(0.0);
    if (here.a > 1e-4) {
        let height = here.r / here.a;
        var occlusion = 0.0;
        var weights = 0.0;
        for (var i = 0; i < AO_TAPS; i++) {
            let f = (f32(i) + 0.5) / f32(AO_TAPS);
            let angle = f32(i) * GOLDEN_ANGLE;
            let offset = vec2<f32>(cos(angle), sin(angle)) * (sqrt(f) * post.ao.x);
            // Near taps count more than far ones.
            let weight = 1.0 - 0.7 * f;
            weights += weight;
            let uv = (frag.xy + offset) / size;
            if (uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0) {
                let tap = textureSampleLevel(source, linear_sampler, uv, 0.0);
                if (tap.a > 1e-4) {
                    let above = tap.r / tap.a - height;
                    occlusion += weight * tap.a * smoothstep(0.0, post.ao.y, above);
                }
            }
        }
        let ao = clamp(1.0 - post.ao.z * occlusion / max(weights, 1e-6), post.ao.w, 1.0);
        result = vec4<f32>(vec3<f32>(ao) * here.a, here.a);
    }
    return result;
}

// The image the UV work area shows: inside the cards the hair lies on the background colour
// of the channel, outside everything is transparent. The output is premultiplied and holds
// sRGB-encoded values, which is what the UI expects of a native texture.
@fragment
fn fs_present(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(frag.xy));
    let value = textureLoad(source, p, 0);
    var result = value;
    if (post.background.w > 0.5) {
        let cover = max(textureLoad(card_mask, p, 0).r, value.a);
        result = vec4<f32>(value.rgb + post.background.rgb * (cover - value.a), cover);
    }
    return clamp(result, vec4<f32>(0.0), vec4<f32>(1.0));
}
