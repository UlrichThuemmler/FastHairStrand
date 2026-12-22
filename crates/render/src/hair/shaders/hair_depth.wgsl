// Depth-only passes for the meshes of the group PBR-Hair: the shadow map of the key light and
// the id pass (picking, outline, input of SSAO).
//
// The shadow map and the depth and normals for SSAO use the coverage of the hair map, so that
// only the hair counts. The id image, however, gets the whole cards (`fs_id_card`): an outline
// around every single hair of a selected mesh would bury the hair under it, and a card that
// is mostly transparent could hardly be clicked.
//
// Group 0 is the view of the pass: the camera uniform in the id pass, the light matrix in the
// shadow pass. Both begin with the view-projection matrix, which is all that is read here.
// Group 1 holds the draw parameters (read by the id pass only), group 2 the hair bind group
// of `hair.wgsl`.

struct View {
    view_proj: mat4x4<f32>,
};

struct MeshParams {
    tint: vec4<f32>,
    // x: bit 0 = selected · z: mesh id + 1
    flags: vec4<u32>,
};

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var<storage, read> mesh_params: array<MeshParams>;
// rgb = albedo x coverage, a = coverage
@group(2) @binding(1) var map_color: texture_2d<f32>;
@group(2) @binding(4) var map_sampler: sampler;

struct VsIn {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

// --- Shadow map --------------------------------------------------------------------------

struct ShadowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_shadow(in: VsIn) -> ShadowOut {
    var out: ShadowOut;
    out.clip = view.view_proj * vec4<f32>(in.position, 1.0);
    out.uv = in.uv;
    return out;
}

fn gradient_noise(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

// The shadow map has one sample per texel: the coverage is dithered, and the filter of the
// receiver turns the dots back into a density. Half covered hair casts half a shadow.
@fragment
fn fs_shadow(in: ShadowOut) {
    // No colour target: the pass writes depth only.
    let coverage = textureSample(map_color, map_sampler, in.uv).a;
    if coverage <= gradient_noise(floor(in.clip.xy)) {
        discard;
    }
}

// --- Id pass -----------------------------------------------------------------------------

struct IdOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) id: u32,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct IdTargets {
    @location(0) id: u32,
    @location(1) normal: vec4<f32>,
};

@vertex
fn vs_id(in: VsIn) -> IdOut {
    var out: IdOut;
    out.clip = view.view_proj * vec4<f32>(in.position, 1.0);
    // Bit 31 marks selected meshes, exactly as in `id.wgsl`.
    let flags = mesh_params[in.instance].flags;
    out.id = flags.z | ((flags.x & 1u) << 31u);
    out.normal = in.normal;
    out.uv = in.uv;
    return out;
}

// First the whole cards into the id target only: depth-tested against the opaque meshes,
// without writing depth (the pipeline masks the normal target).
@fragment
fn fs_id_card(in: IdOut) -> IdTargets {
    var out: IdTargets;
    out.id = in.id;
    out.normal = vec4<f32>(0.0);
    return out;
}

// Then depth and normals where there is hair, for SSAO (the pipeline masks the id target). A
// fixed threshold: this target has one sample per pixel and its depth is read back, so a
// dither would become noise in the occlusion.
@fragment
fn fs_id_hair(in: IdOut) -> IdTargets {
    let coverage = textureSample(map_color, map_sampler, in.uv).a;
    if coverage < 0.3 {
        discard;
    }
    var out: IdTargets;
    out.id = in.id;
    out.normal = vec4<f32>(normalize(in.normal) * 0.5 + 0.5, 1.0);
    return out;
}
