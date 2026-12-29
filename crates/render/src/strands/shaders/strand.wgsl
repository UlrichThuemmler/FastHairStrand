// Strand renderer: the hair ribbons of `fhs_core::ribbon` and the card rectangles.
//
// One pass draws, card by card:
//   1. the card rectangle: marks the card in the stencil buffer (the clip for its strands),
//      resets the depth and writes the card mask (second colour target),
//   2. the ribbons of the card, back to front and stencil-tested against the card (the depth
//      test by the layer `z` of every hair is optional, see `Occlusion` in `mod.rs`),
//   3. the card rectangle again to take the stencil mark back.
// The stencil works per sample, so the clip edge of a rotated card is antialiased by MSAA.
//
// Colour target 0 holds the value of the selected channel times coverage, alpha = coverage
// (the target is cleared to transparent, the resolve averages the samples). All colour
// arithmetic is done on sRGB-encoded values, exactly like the mockup does on 0–255; nothing is
// linearised and the target is a float format without sRGB encoding. (The pigment colour is
// computed from linear light and encoded before it joins that arithmetic.)

struct Frame {
    // clip = document * clip.xy + clip.zw. The sign of y is part of the scale (y down in the
    // document, up in clip space).
    clip: vec4<f32>,
    // x = minimum hair width in document units, y = 1 for OpenGL normal maps (green up),
    // z, w unused
    params: vec4<f32>,
    // x = channel, see the constants below
    modes: vec4<u32>,
};

struct Strand {
    // Mesh space -> document: columns of the 2x2 matrix (xy, zw).
    matrix: vec4<f32>,
    // xy = translation
    offset: vec4<f32>,
    // rgb = root colour (sRGB 0-1), w = gradient position
    root: vec4<f32>,
    // rgb = tip colour, w = gradient length
    tip: vec4<f32>,
    // x = brightness variation, y = hue variation, z = specular level,
    // w = 1 if the colour comes from the pigment (COL-7): root and tip are tints then
    vary: vec4<f32>,
    // x = melanin, y = redness, z = melanin variation, w = saturation (COL-8)
    pigment: vec4<f32>,
    // rgb = dye (sRGB 0-1)
    dye: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var<uniform> strand: Strand;

// Channel numbers (`frame.modes.x`) follow the order of `fhs_core::DisplayChannel::ALL`:
// 0 shaded, 1 albedo, 2 alpha, 3 specular, 4 depth, 5 normal, 6 direction, 7 root-tip, 8 id.
// Ambient occlusion (9) is not drawn here: it is derived from the depth image afterwards
// (`post.wgsl`).

struct RibbonIn {
    @location(0) position: vec2<f32>,
    @location(1) normal: vec2<f32>,
    @location(2) t: f32,
    @location(3) side: f32,
    @location(4) width: f32,
    // z (layer, larger = in front), id, brightness random, hue random
    @location(5) spline: vec4<f32>,
};

struct RibbonOut {
    @builtin(position) clip: vec4<f32>,
    // x = UV length along the hair, y = cross coordinate -1 .. 1
    @location(0) t_side: vec2<f32>,
    @location(1) spline: vec4<f32>,
    // xy = unit vector across the hair (towards side = +1), zw = unit vector along the hair,
    // both in document space
    @location(2) frame_axes: vec4<f32>,
};

struct Targets {
    @location(0) value: vec4<f32>,
    @location(1) mask: vec4<f32>,
};

fn to_document(v: vec2<f32>) -> vec2<f32> {
    return strand.matrix.xy * v.x + strand.matrix.zw * v.y;
}

@vertex
fn vs_ribbon(in: RibbonIn) -> RibbonOut {
    // The edge is computed here and not in the tessellation so that thin hair keeps a minimum
    // width in pixels at every zoom without new vertex data.
    let half_width = max(in.width, frame.params.x) * 0.5;
    let local = in.position + in.normal * (in.side * half_width);
    let doc = to_document(local) + strand.offset.xy;
    // Along the hair in mesh space: the normal turned back by 90 degrees (the tessellation
    // builds the normal as (-ty, tx)). Transformed separately so that a mirrored card keeps
    // the true direction.
    let along = vec2<f32>(in.normal.y, -in.normal.x);

    var out: RibbonOut;
    out.clip = vec4<f32>(
        doc * frame.clip.xy + frame.clip.zw,
        clamp(in.spline.x, 0.0, 1.0),
        1.0,
    );
    out.t_side = vec2<f32>(in.t, in.side);
    out.spline = in.spline;
    out.frame_axes = vec4<f32>(to_document(in.normal), to_document(along));
    return out;
}

// The constants of `fhs_core::color::pigment`, which names their sources.
const EUMELANIN = vec3<f32>(0.419, 0.697, 1.37);
const PHEOMELANIN = vec3<f32>(0.187, 0.4, 1.05);
const PIGMENT_BLACK = 8.0;
const PIGMENT_RED_WEIGHT = 0.419 / 0.187;
const PIGMENT_PATH = 2.0;
const PIGMENT_SURFACE = 0.008;
const PIGMENT_SPREAD = 0.25;

fn srgb_encode(light: vec3<f32>) -> vec3<f32> {
    let low = light * 12.92;
    let high = 1.055 * pow(light, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(high, low, light <= vec3<f32>(0.0031308));
}

// `fhs_core::StrandColor::pigment`: the colour of the pigment of one hair times the dye
// (COL-7). The melanin of the hair is spread by its brightness random.
fn pigment_color(val: f32) -> vec3<f32> {
    let m = clamp(strand.pigment.x - val * strand.pigment.z * PIGMENT_SPREAD, 0.0, 1.0);
    let r = clamp(strand.pigment.y, 0.0, 1.0);
    let c = PIGMENT_BLACK * m * m;
    let sigma = c * ((1.0 - r) * EUMELANIN + r * PIGMENT_RED_WEIGHT * PHEOMELANIN);
    let through = exp(-PIGMENT_PATH * sigma);
    let light = vec3<f32>(PIGMENT_SURFACE) + (1.0 - PIGMENT_SURFACE) * through;
    // `pigment::saturate`: towards the grey of the same brightness; unchanged at 1.
    let color = srgb_encode(light);
    let s = clamp(strand.pigment.w, 0.0, 1.0);
    let grey = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    return (vec3<f32>(grey) * (1.0 - s) + color * s) * strand.dye.rgb;
}

// `fhs_core::StrandColor::albedo`: the root -> tip blend is evaluated per pixel on the UV
// length, independent of the segment count (spec COL-2).
fn albedo(t: f32, val: f32, hue: f32, shade: f32) -> vec3<f32> {
    let grad_pos = strand.root.w;
    let grad_len = strand.tip.w;
    var k = clamp((t - (grad_pos - grad_len * 0.5)) / max(grad_len, 0.001), 0.0, 1.0);
    k = k * k * (3.0 - 2.0 * k);
    let base = mix(strand.root.rgb, strand.tip.rgb, k) * ((1.0 + val * strand.vary.x) * shade);
    let h = hue * strand.vary.y;
    let rgb = base * vec3<f32>(1.0 + h, 1.0, 1.0 - h);
    if (strand.vary.w > 0.5) {
        return rgb * pigment_color(val);
    }
    return rgb;
}

fn safe_normalize(v: vec2<f32>, fallback: vec2<f32>) -> vec2<f32> {
    let l = length(v);
    if (l > 1e-6) {
        return v / l;
    }
    return fallback;
}

@fragment
fn fs_ribbon(in: RibbonOut) -> Targets {
    let t = clamp(in.t_side.x, 0.0, 1.0);
    let side = clamp(in.t_side.y, -1.0, 1.0);
    let z = clamp(in.spline.x, 0.0, 1.0);
    let id = in.spline.y;
    let val = in.spline.z;
    let hue = in.spline.w;

    var rgb = vec3<f32>(1.0);
    switch frame.modes.x {
        case 0u {
            // Shaded: albedo darkened towards the back.
            rgb = albedo(t, val, hue, 0.58 + 0.42 * z);
        }
        case 1u {
            rgb = albedo(t, val, hue, 1.0);
        }
        case 3u {
            rgb = vec3<f32>(strand.vary.z * (0.5 + 0.5 * z) * (1.0 + 0.3 * val));
        }
        case 4u {
            // Depth: the layer of the hair that is visible here. The floor keeps the hair
            // at the very back apart from "no hair" (black).
            rgb = vec3<f32>(0.2 + 0.8 * z);
        }
        case 5u {
            // Tangent-space normal of a round cross-section: across the hair the normal
            // turns from one side over "towards the viewer" to the other side.
            let across = safe_normalize(in.frame_axes.xy, vec2<f32>(1.0, 0.0));
            var n = vec3<f32>(across * side, sqrt(max(1.0 - side * side, 0.0)));
            // Document y points down. DirectX normal maps have green pointing down as
            // well, OpenGL maps flip it.
            if (frame.params.y > 0.5) {
                n.y = -n.y;
            }
            rgb = n * 0.5 + vec3<f32>(0.5);
        }
        case 6u {
            // Direction (flow) of the hair in the texture, root -> tip.
            let along = safe_normalize(in.frame_axes.zw, vec2<f32>(0.0, 1.0));
            rgb = vec3<f32>(
                (128.0 + along.x * 127.0) / 255.0,
                (128.0 - along.y * 127.0) / 255.0,
                0.0,
            );
        }
        case 7u {
            rgb = vec3<f32>(t);
        }
        case 8u {
            rgb = vec3<f32>(0.12 + 0.88 * id);
        }
        default {
            // Alpha: plain coverage.
            rgb = vec3<f32>(1.0);
        }
    }

    var out: Targets;
    out.value = vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    out.mask = vec4<f32>(0.0);
    return out;
}

@vertex
fn vs_card(@location(0) doc: vec2<f32>) -> @builtin(position) vec4<f32> {
    // Depth 0 is "behind every hair": the rectangle resets the depth inside the card, so a
    // later card lies on top of an earlier one where they overlap.
    return vec4<f32>(doc * frame.clip.xy + frame.clip.zw, 0.0, 1.0);
}

@fragment
fn fs_card() -> Targets {
    var out: Targets;
    // Only the mask is written (the value target is masked out in the pipeline).
    out.value = vec4<f32>(0.0);
    out.mask = vec4<f32>(1.0);
    return out;
}
